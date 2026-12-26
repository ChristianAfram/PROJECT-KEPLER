//! Points, lines and luck for the plan of a settlement. Metres from its square,
//! x to the east and y to the north. No engine in here: the plan is built and
//! looked at without one.

use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::ops::{Add, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct P {
    pub x: f64,
    pub y: f64,
}

pub const fn p(x: f64, y: f64) -> P {
    P { x, y }
}

impl Add for P {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        p(self.x + o.x, self.y + o.y)
    }
}
impl Sub for P {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        p(self.x - o.x, self.y - o.y)
    }
}
impl Mul<f64> for P {
    type Output = Self;
    fn mul(self, k: f64) -> Self {
        p(self.x * k, self.y * k)
    }
}
impl Neg for P {
    type Output = Self;
    fn neg(self) -> Self {
        p(-self.x, -self.y)
    }
}

impl P {
    pub fn polar(angle: f64, metres: f64) -> Self {
        let (sin, cos) = angle.sin_cos();
        p(cos * metres, sin * metres)
    }
    pub fn dot(self, o: Self) -> f64 {
        self.x * o.x + self.y * o.y
    }
    pub fn cross(self, o: Self) -> f64 {
        self.x * o.y - self.y * o.x
    }
    pub fn len(self) -> f64 {
        self.dot(self).sqrt()
    }
    pub fn to(self, o: Self) -> f64 {
        (o - self).len()
    }
    pub fn angle(self) -> f64 {
        self.y.atan2(self.x)
    }
    pub fn unit(self) -> Self {
        let len = self.len();
        if len > 1e-12 {
            self * (1.0 / len)
        } else {
            p(1.0, 0.0)
        }
    }
    /// A quarter turn to the left.
    pub fn left(self) -> Self {
        p(-self.y, self.x)
    }
    pub fn mix(self, o: Self, t: f64) -> Self {
        self + (o - self) * t
    }
}

/// The turn from `a` to `b`, between half a turn right and half a turn left.
pub fn turn(a: f64, b: f64) -> f64 {
    (b - a + PI).rem_euclid(TAU) - PI
}

/// The same for lines, that have no front: at most a quarter turn.
pub fn lean(a: f64, b: f64) -> f64 {
    (b - a + FRAC_PI_2).rem_euclid(PI) - FRAC_PI_2
}

/// The share of the way from `a` to `b` that is nearest to `at`.
pub fn nearest_on(at: P, a: P, b: P) -> f64 {
    let ab = b - a;
    ((at - a).dot(ab) / ab.dot(ab).max(1e-12)).clamp(0.0, 1.0)
}

pub fn off(at: P, a: P, b: P) -> f64 {
    at.to(a.mix(b, nearest_on(at, a, b)))
}

pub fn off_line(at: P, line: &[P]) -> f64 {
    line.windows(2)
        .map(|s| off(at, s[0], s[1]))
        .fold(f64::MAX, f64::min)
}

/// Where `ab` meets `cd`, as shares of both.
pub fn meet(a: P, b: P, c: P, d: P) -> Option<(f64, f64)> {
    let (r, s) = (b - a, d - c);
    let across = r.cross(s);
    if across.abs() < 1e-12 {
        return None;
    }
    let (t, u) = ((c - a).cross(s) / across, (c - a).cross(r) / across);
    ((0.0..=1.0).contains(&t) && (0.0..1.0).contains(&u)).then_some((t, u))
}

/// A line that knows its length at every point.
#[derive(Clone, Debug, Default)]
pub struct Line {
    pub at: Vec<P>,
    far: Vec<f64>,
}

impl Line {
    pub fn new(at: Vec<P>) -> Self {
        let mut far = Vec::with_capacity(at.len());
        let mut sum = 0.0;
        for i in 0..at.len() {
            sum += if i > 0 { at[i - 1].to(at[i]) } else { 0.0 };
            far.push(sum);
        }
        Self { at, far }
    }
    pub fn len(&self) -> f64 {
        self.far.last().copied().unwrap_or(0.0)
    }
    pub fn far(&self, i: usize) -> f64 {
        self.far[i]
    }
    pub fn point(&self, metres: f64) -> P {
        let i = self.far.partition_point(|f| *f <= metres);
        if i == 0 {
            return self.at[0];
        }
        if i >= self.at.len() {
            return self.at[self.at.len() - 1];
        }
        let (a, b) = (self.far[i - 1], self.far[i]);
        self.at[i - 1].mix(self.at[i], (metres - a) / (b - a).max(1e-12))
    }
    /// The points strictly between two lengths, with the ends.
    pub fn part(&self, from: f64, to: f64) -> Vec<P> {
        let mut out = vec![self.point(from)];
        let between = |i: &usize| self.far[*i] > from + 1e-6 && self.far[*i] < to - 1e-6;
        out.extend((0..self.at.len()).filter(between).map(|i| self.at[i]));
        out.push(self.point(to));
        out
    }
}

fn scramble(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// One number out of several.
pub fn number(of: &[u64]) -> u64 {
    of.iter()
        .fold(0x6B65_706C_6572, |n, k| scramble(n ^ scramble(*k)))
}

/// Chance that hangs on a name and nothing else.
#[derive(Clone, Debug)]
pub struct Luck(u64);

impl Luck {
    pub fn of(name: &[u64]) -> Self {
        Self(number(name))
    }
    pub fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        (scramble(self.0) >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }
    /// Between minus and plus this.
    pub fn sway(&mut self, most: f64) -> f64 {
        self.range(-most, most)
    }
    pub fn chance(&mut self, share: f64) -> bool {
        self.unit() < share
    }
}

/// A rectangle: its middle, the direction of its width, and half of both sizes.
#[derive(Clone, Copy, Debug)]
pub struct Slab {
    pub at: P,
    pub along: P,
    pub half: P,
}

impl Slab {
    pub fn corners(&self) -> [P; 4] {
        let (u, v) = (self.along * self.half.x, self.along.left() * self.half.y);
        [
            self.at - u - v,
            self.at + u - v,
            self.at + u + v,
            self.at - u + v,
        ]
    }

    /// Whether two lie on each other by more than a hand's breadth.
    pub fn hits(&self, o: &Self) -> bool {
        const TOUCH: f64 = 0.12;
        let apart = o.at - self.at;
        if apart.len() > self.half.len() + o.half.len() {
            return false;
        }
        [(self, o), (o, self)].into_iter().all(|(a, b)| {
            let (c, s) = (a.along.dot(b.along).abs(), a.along.cross(b.along).abs());
            let wide = a.half.x + b.half.x * c + b.half.y * s;
            let deep = a.half.y + b.half.x * s + b.half.y * c;
            apart.dot(a.along).abs() < wide - TOUCH && apart.cross(a.along).abs() < deep - TOUCH
        })
    }
}
