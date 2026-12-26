//! Seeded randomness.
//!
//! No generator state is ever stored. A [`Dice`] is derived from the world
//! seed, a stream name and the current tick, so loading a save or branching
//! cannot disturb the sequence, and one system drawing more numbers never
//! shifts another system's luck.

use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{Rng, SeedableRng};

pub struct Dice(ChaCha8Rng);

impl Dice {
    pub fn new(seed: u64, stream: &str, tick: i64) -> Self {
        let mut h = blake3::Hasher::new();
        h.update(&seed.to_le_bytes());
        h.update(&tick.to_le_bytes());
        h.update(stream.as_bytes());
        Self(ChaCha8Rng::from_seed(*h.finalize().as_bytes()))
    }

    /// Uniform in `[0, 1)`.
    pub fn unit(&mut self) -> f64 {
        (self.0.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Uniform in `[lo, hi)`.
    pub fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }

    /// Uniform integer in `0..n`. `n` must be positive.
    pub fn below(&mut self, n: usize) -> usize {
        assert!(n > 0, "cannot draw from an empty range");
        ((u128::from(self.0.next_u64()) * n as u128) >> 64) as usize
    }

    /// True with probability `p`. Always consumes exactly one draw.
    pub fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }

    /// Roughly normal: mean 0, standard deviation 1, bounded by +-6.
    pub fn bell(&mut self) -> f64 {
        (0..12).map(|_| self.unit()).sum::<f64>() - 6.0
    }

    /// Eight numbers in `0..256` from one draw, for much small luck at once.
    pub fn bytes(&mut self) -> [u8; 8] {
        self.0.next_u64().to_le_bytes()
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_key_same_sequence_and_streams_are_independent() {
        let draw = |seed, stream, tick| {
            let mut d = Dice::new(seed, stream, tick);
            [d.unit(), d.unit(), d.unit()]
        };
        assert_eq!(draw(7, "weather", 60), draw(7, "weather", 60));
        assert_ne!(draw(7, "weather", 60), draw(7, "people", 60));
        assert_ne!(draw(7, "weather", 60), draw(7, "weather", 120));
        assert_ne!(draw(7, "weather", 60), draw(8, "weather", 60));
    }
}
