//! A settlement as it shows from orbit: how grey each square kilometre is and how
//! much light it sends up at night. Only from the counts, without laying it out.
//!
//! `approximate`: a quarter counts as an even disc.

use std::collections::BTreeMap;

use kepler_sim::growth::{Era, Growth, radians};

/// One square kilometre.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spread {
    /// Share of it that is roofs, streets and yards, 0 to 1.
    pub grey: f32,
    /// People whose windows and street lamps burn there after dusk.
    pub light: f32,
}

/// Points across a quarter at which it is counted.
const ACROSS: i32 = 12;

/// Ground that a house takes with its street and yard, square metres.
fn plot(era: Era) -> f32 {
    match era {
        Era::Wood => 330.0,
        Era::Stone => 260.0,
        Era::Brick => 300.0,
        Era::Rail => 420.0,
        Era::Wires => 900.0,
    }
}

/// By kilometres east and north of the square: cell (0, 0) begins at the square.
pub fn spread(growth: &Growth) -> BTreeMap<(i32, i32), Spread> {
    let mut out: BTreeMap<(i32, i32), Spread> = BTreeMap::new();
    for q in &growth.quarters {
        let (from, to) = (f32::from(q.from_m), f32::from(q.to_m));
        // The founders' village lies round the square and not beside it.
        let (away, half) = if q.id == 0 {
            (0.0, to)
        } else {
            ((from + to) / 2.0, (to - from) / 2.0)
        };
        let angle = radians(q.bearing);
        let middle = [away * angle.cos(), away * angle.sin()];
        let step = 2.0 / ACROSS as f32;
        let places = (0..ACROSS * ACROSS).filter_map(|i| {
            let [x, y] = [i % ACROSS, i / ACROSS].map(|v| (v as f32 + 0.5) * step - 1.0);
            (x * x + y * y <= 1.0).then_some([middle[0] + x * half, middle[1] + y * half])
        });
        let places: Vec<_> = places.collect();
        let each = 1.0 / places.len().max(1) as f32;
        let stands = f32::from(q.lived_in.saturating_add(q.empty));
        for at in places {
            let cell = at.map(|v| (v / 1_000.0).floor() as i32);
            let here = out.entry((cell[0], cell[1])).or_default();
            here.grey += stands * plot(q.era) * each / 1e6;
            here.light += q.heads as f32 * each;
        }
    }
    for cell in out.values_mut() {
        cell.grey = cell.grey.min(1.0);
    }
    out
}
