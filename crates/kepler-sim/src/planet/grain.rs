//! Seeded noise on the sphere, and the queue every spreading loop here uses.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use noise::{NoiseFn, Perlin};

use super::sphere::{Dir, add, dot, scale};
use crate::dice::Dice;

/// A turn about an axis that is nobody's.
const TURN: [Dir; 3] = [[0.0, 0.8, 0.6], [-0.8, 0.36, -0.48], [-0.6, -0.48, 0.64]];

/// Smooth noise in about -1..=1. Frequencies are waves per planet radius.
#[derive(Clone, Debug)]
pub struct Grain(Perlin);

impl Grain {
    pub fn new(seed: u64, stream: &str) -> Self {
        Self(Perlin::new(Dice::new(seed, stream, 0).below(1 << 32) as u32))
    }

    fn at(&self, p: Dir, waves: f64) -> f64 {
        // Off the lattice's own planes, where the noise is zero.
        self.0.get(add(scale(p, waves), [0.37, 11.71, 5.13]))
    }

    /// Octaves of halving size and weight.
    pub fn rough(&self, p: Dir, waves: f64, octaves: u32) -> f64 {
        self.sum(p, waves, octaves, |n| n)
    }

    /// The same with sharp crests: near 1 on a crest, near -1 between.
    pub fn crests(&self, p: Dir, waves: f64, octaves: u32) -> f64 {
        self.sum(p, waves, octaves, |n| 1.0 - 3.2 * n.abs())
    }

    /// The lattice behind the noise shows along its own axes, one of which is the
    /// planet's: so each octave is turned against the last.
    fn sum(&self, p: Dir, waves: f64, octaves: u32, shape: impl Fn(f64) -> f64) -> f64 {
        let (mut sum, mut weight, mut waves, mut p) = (0.0, 1.0, waves, p);
        for _ in 0..octaves {
            p = TURN.map(|row| dot(row, p));
            sum += weight * shape(self.at(p, waves));
            weight *= 0.5;
            waves *= 2.03;
        }
        sum / 1.4
    }

    /// A push in some direction, to bend whatever would otherwise be straight.
    pub fn push(&self, p: Dir, waves: f64, octaves: u32) -> Dir {
        let far = [[0.0; 3], [31.4, 0.0, 7.7], [3.9, 27.1, 0.0]];
        far.map(|o| self.rough(add(p, scale(o, 1.0 / waves)), waves, octaves))
    }
}

pub fn smooth(from: f64, to: f64, x: f64) -> f64 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 1 at the middle, falling off over `width`.
pub fn hump(x: f64, middle: f64, width: f64) -> f64 {
    let t = (x - middle) / width;
    (-t * t).exp()
}

/// Reads a curve given by points with rising `x`.
pub fn curve(points: &[(f64, f64)], x: f64) -> f64 {
    let mut last = points[0];
    for &p in points {
        if x < p.0 {
            let t = ((x - last.0) / (p.0 - last.0)).max(0.0);
            return last.1 + (p.1 - last.1) * t;
        }
        last = p;
    }
    last.1
}

/// Cells by value, lowest first, equal ones by number.
#[derive(Default)]
pub struct Queue(BinaryHeap<Entry>);

#[derive(PartialEq)]
struct Entry(f64, usize);

impl Eq for Entry {}

impl Ord for Entry {
    fn cmp(&self, other: &Self) -> Ordering {
        other.0.total_cmp(&self.0).then(other.1.cmp(&self.1))
    }
}

impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Queue {
    pub fn push(&mut self, value: f64, cell: usize) {
        self.0.push(Entry(value, cell));
    }

    pub fn pop(&mut self) -> Option<(f64, usize)> {
        self.0.pop().map(|e| (e.0, e.1))
    }
}
