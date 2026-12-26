//! Where trees stand round a settlement.
//!
//! What grew there before anybody came is fixed by the site: the forest of the
//! valley with a ragged edge. People clear it from the square outwards, as far as
//! so many mouths need fields, and what lies deepest in a wood goes last. No field
//! and no quarter is asked, so a wood only ever shrinks where it stood, and only
//! comes back on ground that fewer people have left.
//!
//! `approximate`: heads are counted, which tree they felled is not.

use kepler_sim::growth::Growth;

use super::geo::{P, number, p};

/// Ground that a head needs, and the farthest that anybody goes to a field.
const M2_A_HEAD: f64 = 11_000.0;
const FARTHEST_M: f64 = 9_000.0;
/// Share of the ground about that is forest from which on trees stand, where
/// nobody clears and where everybody does.
const WILD: f64 = 0.5;
const TAME: f64 = 1.35;
/// How far the edge wanders, as a share of cover.
const RAGGED: f64 = 0.24;

/// How far from the square the land is farmed, metres.
pub fn farmed(growth: &Growth) -> f64 {
    let ground = growth.heads() as f64 * M2_A_HEAD;
    (ground / std::f64::consts::PI).sqrt().min(FARTHEST_M)
}

/// Smooth noise in -1..1, one feature in `scale` metres.
pub fn noise(seed: u64, at: P, scale: f64, salt: u64) -> f64 {
    let (x, y) = (at.x / scale, at.y / scale);
    let (i, j) = (x.floor(), y.floor());
    let soft = |t: f64| t * t * (3.0 - 2.0 * t);
    let (fx, fy) = (soft(x - i), soft(y - j));
    let of = |a: f64, b: f64| {
        let name = [seed, salt, (i + a) as i64 as u64, (j + b) as i64 as u64];
        number(&name) as f64 / u64::MAX as f64
    };
    let low = of(0.0, 0.0) + (of(1.0, 0.0) - of(0.0, 0.0)) * fx;
    let high = of(0.0, 1.0) + (of(1.0, 1.0) - of(0.0, 1.0)) * fx;
    (low + (high - low) * fy) * 2.0 - 1.0
}

/// How deep in the first forest a place lies: over a half trees stood there. `cover`
/// is the share of forest about a point.
pub fn depth(seed: u64, at: P, cover: &dyn Fn(P) -> f64) -> f64 {
    let bent = at
        + p(
            110.0 * noise(seed, at, 320.0, 71) + 45.0 * noise(seed, at, 90.0, 72),
            110.0 * noise(seed, at, 320.0, 73) + 45.0 * noise(seed, at, 90.0, 74),
        );
    let fine = 0.7 * noise(seed, at, 170.0, 75) + 0.3 * noise(seed, at, 42.0, 76);
    cover(bent) + RAGGED * fine
}

/// Whether trees stand where the forest was so deep, with the land farmed so far.
/// Slopes that no plough climbs keep theirs.
pub fn stands(depth: f64, from_square: f64, farmed: f64, is_steep: bool) -> bool {
    if is_steep || farmed <= 0.0 {
        return depth > WILD;
    }
    let near = (1.0 - from_square / farmed).clamp(0.0, 1.0);
    depth > WILD + (TAME - WILD) * (2.0 * near).min(1.0)
}
