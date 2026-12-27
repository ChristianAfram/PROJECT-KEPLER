//! What the village's land looks like from high above, as one picture: the open ground,
//! the fields and the woods in the colours of `scans/land.wesl` and `fields.wesl`,
//! each at its mean over a few metres. The planet's ground takes it on round a village
//! that stands (`globe/ground.wesl`), so that the two pictures tell of one land.

use bevy::prelude::*;
use kepler_sim::World;
use kepler_sim::valley::Valley;

use super::ground::{Look, RiverRows, made_of};
use super::{fields, smooth, woodland};
use crate::scans::biome::Biome;
use crate::worn::{COBBLES, FIELD, LANE, Worn, YARD};

/// The picture is a square this wide round the village square, kilometres.
pub const LIKENESS_KM: f64 = 16.0;
pub const LIKENESS_SIDE: usize = 2_048;
const TEXEL_M: f32 = (LIKENESS_KM * 1_000.0) as f32 / LIKENESS_SIDE as f32;

fn hash(p: Vec2) -> f32 {
    let mut q = (Vec3::new(p.x, p.y, p.x) * 0.1031).map(|v| v - v.floor());
    q += q.dot(q.yzx() + 33.33);
    let v = (q.x + q.y) * q.z;
    v - v.floor()
}

/// As `noise` in `scans/meadow.wesl`, so that the patches lie where they lie there.
fn noise(p: Vec2) -> f32 {
    let i = p.floor();
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let low = hash(i).lerp(hash(i + Vec2::X), u.x);
    let high = hash(i + Vec2::Y).lerp(hash(i + Vec2::ONE), u.x);
    low.lerp(high, u.y)
}

fn step(lo: f32, hi: f32, x: f32) -> f32 {
    if hi >= lo {
        smooth(lo, hi, x)
    } else {
        1.0 - smooth(hi, lo, x)
    }
}

struct Painter<'a> {
    valley: &'a Valley,
    worn: &'a Worn,
    biome: &'static Biome,
    tint: Vec3,
    dry: f32,
    snow: f32,
    leafless: f32,
}

impl Painter<'_> {
    fn meadow(&self, at: Vec2, broad: f32) -> Vec3 {
        let patchy = 0.5 + 0.5 * (broad - 0.5);
        let mut c = Vec3::new(0.128, 0.150, 0.061);
        c = c.lerp(Vec3::new(0.176, 0.178, 0.080), step(0.34, 0.82, patchy));
        c = c.lerp(
            Vec3::new(0.104, 0.136, 0.048),
            step(0.48, 0.90, broad * 0.5 + 0.25),
        );
        let bent = at
            + 80.0
                * Vec2::new(
                    noise(at / 95.0 + Vec2::splat(3.0)),
                    noise(at / 95.0 + Vec2::splat(51.0)),
                );
        let stands = noise(bent / 230.0 + Vec2::splat(21.0)) * 0.62
            + noise(bent / 77.0 + Vec2::splat(9.0)) * 0.38;
        c *= Vec3::ONE.lerp(Vec3::new(0.66, 0.73, 0.60), 0.8 * step(0.50, 0.66, stands));
        c = c.lerp(
            Vec3::new(0.215, 0.200, 0.102),
            0.6 * step(0.47, 0.32, stands),
        );
        let straw = 0.32 * step(0.50, 0.92, 0.5 + 0.35 * (patchy - 0.5));
        c = c.lerp(Vec3::new(0.270, 0.228, 0.105), straw) * self.tint;
        let parched = (self.dry * (0.75 + 0.9 * (broad - 0.35))).clamp(0.0, 1.0);
        c.lerp(Vec3::new(0.250, 0.212, 0.105), parched * 0.75)
    }

    fn growth(&self, c: Vec3, at: Vec2, steep: f32, damp: f32) -> Vec3 {
        let far = smooth(450.0, 1_300.0, at.length());
        if far <= 0.0 {
            return c;
        }
        let n = |scale: f32, off: f32| noise(at / scale + Vec2::splat(off));
        let heath = smooth(
            0.50,
            0.92,
            n(290.0, 5.0) + 0.35 * (n(97.0, 0.0) - 0.5) + steep * 1.3,
        );
        let tone =
            Vec3::new(0.100, 0.072, 0.048).lerp(Vec3::new(0.135, 0.100, 0.038), n(131.0, 0.0));
        let ridge = smooth(0.48, 0.88, n(470.0, 19.0));
        let rush = smooth(0.56, 0.88, n(180.0, 37.0) + damp * 0.3);
        let out = c.lerp(
            Vec3::new(0.215, 0.180, 0.075) * self.tint,
            ridge * 0.6 * far,
        );
        let out = out.lerp(Vec3::new(0.055, 0.075, 0.032), rush * 0.7 * far);
        out.lerp(tone, heath * 0.65 * far)
    }

    /// `turf` in `scans/meadow.wesl`, its small patches at their mean.
    fn turf(&self, c: Vec3, at: Vec2) -> Vec3 {
        match self.biome.id() as i32 {
            1 => {
                let groves = 0.6 * (0.375 + 0.25 * noise(at / 160.0 + Vec2::splat(7.0)))
                    + 0.4 * noise(at / 190.0 + Vec2::splat(17.0));
                let cover = smooth(0.38, 0.62, groves);
                Vec3::new(0.285, 0.180, 0.090)
                    .lerp(c * Vec3::new(0.78, 0.98, 0.70), 0.08 + 0.87 * cover)
            }
            2 => {
                let garden = 0.375 + 0.25 * noise(at / 160.0 + Vec2::splat(7.0));
                let tawny = 0.9 * smooth(0.40, 0.72, garden);
                (c * Vec3::new(0.85, 0.82, 0.70))
                    .lerp(Vec3::new(0.210, 0.142, 0.052), tawny)
                    .lerp(Vec3::new(0.062, 0.098, 0.014), 0.25)
            }
            3 => {
                let wide = noise(at / 260.0 + Vec2::splat(5.0)) - 0.5;
                let (n, m) = (0.5 + 0.45 * wide, 0.5 - 0.35 * wide);
                let out = Vec3::new(0.275, 0.180, 0.062)
                    .lerp(Vec3::new(0.100, 0.102, 0.036), smooth(0.30, 0.66, n))
                    .lerp(Vec3::new(0.095, 0.056, 0.040), smooth(0.48, 0.74, m));
                let home = 1.0 - smooth(170.0, 330.0, at.length() + 120.0 * (n - 0.5));
                out.lerp(c * Vec3::new(1.0, 0.93, 0.85), home * 0.75)
            }
            _ => c,
        }
    }

    /// Colour, linear, and how wooded it is.
    fn at(&self, p: [f32; 2], column: &RiverRows) -> Vec4 {
        let square = Vec2::from(self.valley.square);
        let off = Vec2::from(p) - square;
        let at = Vec2::new(off.x, -off.y);
        let ([first, rock, damp, lies], up) = made_of(self.valley, p, column);
        let land = self.biome.id() as i32;
        let is_bare_land = land == 1;
        let steep = 1.0 - up.y;
        let broad = noise(at / 610.0) * 0.6 + noise(at / 173.0) * 0.4;
        let tones = |kind: usize| self.biome.tones(kind);
        let mean = |kind: usize, share: f32| tones(kind)[0].lerp(tones(kind)[1], share);

        let mut c = self.meadow(at, broad);
        if land == 0 || land == 2 {
            c = self.growth(c, at, steep, damp);
        }
        c = self.turf(c, at);
        c = c.lerp(
            Vec3::new(0.050, 0.092, 0.026) * Vec3::ONE.lerp(self.tint, 0.6),
            0.7 * smooth(0.12, 0.6, damp),
        );
        let bank = smooth(0.72, 0.95, damp) * smooth(0.35, 0.65, noise(at / 23.0));
        c = c.lerp(tones(5)[0], bank);
        if is_bare_land {
            let drawn = Vec2::new(at.x * 0.86 + at.y * 0.51, (at.y * 0.86 - at.x * 0.51) * 2.2);
            let streaks = noise(Vec2::new(drawn.x / 700.0, drawn.y / 230.0) + Vec2::splat(3.0));
            let dunes = smooth(
                0.24,
                0.80,
                noise(drawn / 3_100.0 + Vec2::splat(8.0)) * 0.66
                    + noise(drawn / 900.0) * 0.17
                    + streaks * 0.17,
            );
            let plain = mean(1, 0.5).lerp(mean(8, 0.5), dunes);
            c = c.lerp(plain, smooth(0.44, 0.56, first));
        }
        c = c.lerp(mean(4, broad), smooth(0.40, 0.62, rock + steep * 0.75));

        let worn = self.worn.at(p);
        let inside = |channel: usize| smooth(0.35, 0.65, worn[channel]);
        c = c.lerp(tones(2)[0], inside(FIELD));
        c = c.lerp(mean(3, 0.5), inside(LANE).max(0.9 * inside(YARD)));
        c = c.lerp(tones(6)[0], inside(COBBLES));
        c *= 0.88 + 0.24 * noise(at / 1_490.0);

        let snow = smooth(0.0, 0.35, self.snow * 1.6 * lies - 0.38) * smooth(0.0, 0.1, self.snow);
        c = c.lerp(tones(7)[0], snow);

        let wood = if is_bare_land {
            0.0
        } else {
            woodland(self.valley, p)
        };
        let fir = smooth(
            0.42,
            0.62,
            noise(at / 260.0 + Vec2::splat(66.0)) + self.biome.fir(),
        );
        let crowns = (Vec3::new(0.052, 0.082, 0.022) * Vec3::ONE.lerp(self.tint, 0.8))
            .lerp(Vec3::new(0.066, 0.054, 0.041), self.leafless)
            .lerp(Vec3::new(0.018, 0.038, 0.020), fir)
            .lerp(Vec3::new(0.6, 0.63, 0.68), 0.45 * self.snow);
        c.lerp(crowns, smooth(0.35, 0.65, wood)).extend(wood)
    }
}

/// The picture, its rows from north to south: sRGB, and the woods as the fourth.
pub fn likeness(valley: &Valley, world: &World, worn: &Worn) -> Vec<u8> {
    let look = Look::of(world);
    let biome = Biome::of(valley.homeland);
    let (tint, dry, snow) = look.shares(biome);
    let painter = Painter {
        valley,
        worn,
        biome,
        tint,
        dry,
        snow,
        leafless: super::forest::leafless(valley.homeland, look.month),
    };
    let half = 0.5 * LIKENESS_SIDE as f32;
    let east = |i: usize| valley.square[0] + (i as f32 + 0.5 - half) * TEXEL_M;
    let north = |j: usize| valley.square[1] - (j as f32 + 0.5 - half) * TEXEL_M;
    let columns: Vec<RiverRows> = (0..LIKENESS_SIDE)
        .map(|i| RiverRows::around(valley, east(i)))
        .collect();
    let mut out = vec![Vec4::ZERO; LIKENESS_SIDE * LIKENESS_SIDE];
    let rows = LIKENESS_SIDE.div_ceil(4);
    std::thread::scope(|threads| {
        for (k, part) in out.chunks_mut(rows * LIKENESS_SIDE).enumerate() {
            let (painter, columns) = (&painter, &columns);
            threads.spawn(move || {
                for (n, texel) in part.iter_mut().enumerate() {
                    let (i, j) = (n % LIKENESS_SIDE, k * rows + n / LIKENESS_SIDE);
                    *texel = painter.at([east(i), north(j)], &columns[i]);
                }
            });
        }
    });
    // The fields lie over all else, strip by strip.
    for (field, colours) in fields::colours(valley, world, dry) {
        let half_m = Vec2::from(field.size) * 0.5;
        let reach = half_m.length();
        let to = |v: f32, from: f32| ((v - from) / TEXEL_M + half).floor().max(0.0) as usize;
        let [x, y] = field.centre;
        let across = to(x - reach, valley.square[0])..=to(x + reach, valley.square[0]);
        let down = to(valley.square[1] - y - reach, 0.0)..=to(valley.square[1] - y + reach, 0.0);
        let back = Vec2::from_angle(-field.angle);
        for j in down.filter(|j| *j < LIKENESS_SIDE) {
            for i in across.clone().filter(|i| *i < LIKENESS_SIDE) {
                let local = back.rotate(Vec2::new(east(i), north(j)) - Vec2::from(field.centre));
                let inside = (half_m - local.abs()).min_element();
                let share = smooth(-0.5 * TEXEL_M, 0.5 * TEXEL_M, inside);
                if share > 0.0 {
                    let strip = (local.x + half_m.x) / field.size[0] * colours.len() as f32;
                    let colour = colours[(strip.max(0.0) as usize).min(colours.len() - 1)];
                    let colour = colour.lerp(Vec3::new(0.72, 0.75, 0.80), 0.8 * snow);
                    let texel = &mut out[j * LIKENESS_SIDE + i];
                    *texel = texel.lerp(colour.extend(0.0), share);
                }
            }
        }
    }
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    out.iter()
        .flat_map(|t| {
            let c = Color::linear_rgb(t.x, t.y, t.z).to_srgba();
            [byte(c.red), byte(c.green), byte(c.blue), byte(t.w)]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kepler_sim::{Homeland, Sim};

    /// The planet shows the fields and woods where the village has them.
    #[test]
    fn world_the_likeness_has_the_fields_and_woods_of_the_land() {
        for land in Homeland::ALL {
            let sim = Sim::found(land, 7);
            let world = sim.world();
            let valley = Valley::generate_in(land, 7);
            let mut images = Assets::default();
            let worn = Worn::new(&valley, &mut images);
            let picture = likeness(&valley, world, &worn);
            let at = |p: [f32; 2]| {
                let [x, y] = [p[0] - valley.square[0], valley.square[1] - p[1]]
                    .map(|v| (v / TEXEL_M) as isize + LIKENESS_SIDE as isize / 2);
                let k = 4 * (y as usize * LIKENESS_SIDE + x as usize);
                [0, 1, 2, 3].map(|c| f32::from(picture[k + c]) / 255.0)
            };
            let (_, strips) = fields::colours(&valley, world, 0.0)
                .next()
                .expect("a field");
            assert!(!strips.is_empty());
            for field in &valley.fields {
                assert_eq!(at(field.centre)[3], 0.0, "{land}: a wood in a field");
            }
            for k in 0..400 {
                let far = 3_000.0 + 9.0 * k as f32;
                let turn = Vec2::from_angle(k as f32 * 2.4) * far;
                let p = [valley.square[0] + turn.x, valley.square[1] + turn.y];
                let wood = if land == Homeland::Desert {
                    0.0
                } else {
                    woodland(&valley, p)
                };
                assert!((at(p)[3] - wood).abs() < 0.35, "{land}: {wood}");
            }
        }
    }
}
