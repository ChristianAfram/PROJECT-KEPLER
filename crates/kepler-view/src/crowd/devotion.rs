//! At prayer. Who prays, and where, is the sim's: it places them at a shrine
//! or on the square. How they hold themselves follows the feeling they pray
//! out of. Whoever trusts stands or kneels upright among the others; whoever
//! fears keeps low and apart.
//!
//! The postures are approximate: there is no motion for kneeling, so the
//! standing figure is set down into the ground to the knees, and tipped
//! forward to bow.

use kepler_sim::World;
use kepler_sim::gods::{Feeling, God};
use kepler_sim::people::{Person, Place};
use kepler_sim::valley::Valley;

use super::{Spot, jitter, polar};

/// How far the fearful keep behind the places of the others, and to the side.
const BEHIND_M: f32 = 3.5;
const ASIDE_M: f32 = 2.0;
/// Rings about the well on the square: for those who trust, and who fear.
const TRUSTING_M: (f32, f32) = (6.0, 4.0);
const FEARING_M: (f32, f32) = (14.0, 8.0);

/// How somebody holds themself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Posture {
    #[default]
    Upright,
    Kneeling,
    Bowed,
}

impl Posture {
    /// How far down the figure is set, metres for one of true size, and how far
    /// it leans forward, radians.
    pub(crate) fn low_and_lean(self) -> (f32, f32) {
        match self {
            Self::Upright => (0.0, 0.0),
            Self::Kneeling => (0.45, 0.0),
            Self::Bowed => (0.5, 0.8),
        }
    }
}

/// The feeling somebody prays out of: that for the god whose shrine they are at,
/// or else the strongest they have for either.
fn feeling(world: &World, person: &Person) -> Option<Feeling> {
    let gods = world.gods.as_ref()?;
    let shrine = match person.place {
        Place::Shrine(at) => gods.shrines.get(at as usize).map(|s| s.god),
        _ => None,
    };
    let held = God::ALL
        .into_iter()
        .filter(|god| shrine.is_none_or(|s| s == *god))
        .filter_map(|god| gods.faith(person.id, god));
    let most = held.max_by_key(|f| f.trust.max(f.fear))?;
    Some(most.strongest())
}

/// Where and how somebody prays whom the sim has at it: `spot` is their place
/// at the shrine, if they are at one.
pub(super) fn pray(world: &World, valley: &Valley, person: &Person, spot: &mut Spot) -> Posture {
    let id = person.id.0;
    let fears = feeling(world, person) == Some(Feeling::Fear);
    match person.place {
        Place::Shrine(_) => {
            if fears {
                let [x, y] = spot.facing;
                let long = x.hypot(y).max(f32::EPSILON);
                let (x, y) = (x / long, y / long);
                let back = BEHIND_M * (1.0 + jitter(id, 0, 41));
                let aside = ASIDE_M * (2.0 * jitter(id, 0, 42) - 1.0);
                spot.at = [
                    spot.at[0] - x * back - y * aside,
                    spot.at[1] - y * back + x * aside,
                ];
            }
        }
        // Kept indoors by the weather.
        Place::Home => spot.indoors = true,
        _ => {
            let (near, wide) = if fears { FEARING_M } else { TRUSTING_M };
            let angle = jitter(id, 0, 43) * std::f32::consts::TAU;
            spot.at = polar(valley.square, angle, near + wide * jitter(id, 0, 44));
            spot.facing = [valley.square[0] - spot.at[0], valley.square[1] - spot.at[1]];
        }
    }
    if fears {
        Posture::Bowed
    } else if jitter(id, 0, 45) < 0.5 {
        Posture::Kneeling
    } else {
        Posture::Upright
    }
}

#[cfg(test)]
mod tests {
    use kepler_sim::clock::HOUR;
    use kepler_sim::people::Activity;
    use kepler_sim::{Homeland, Sim, Tradition, WithGods};

    use super::*;
    use crate::crowd::distance;

    fn spot_at(at: [f32; 2]) -> Spot {
        Spot {
            at,
            indoors: false,
            facing: [0.0, 1.0],
            work: None,
        }
    }

    /// Nobody is set praying by hand: the sim sends them.
    #[test]
    fn whom_the_sim_sends_prays_upright_together_or_low_and_apart() {
        let mut sim = Sim::found_among(Homeland::Valley, 7, Tradition::Living, WithGods::On);
        let valley = Valley::generate_in(Homeland::Valley, 7);
        let (mut upright, mut low) = (0, 0);
        for _ in 0..8 * 360 * 24 {
            sim.advance(HOUR);
            let world = sim.world();
            if world.tick.div_euclid(HOUR) % 24 != 21 {
                continue;
            }
            for &id in &world.residents {
                let person = world.person(id);
                if person.activity != Activity::Praying || person.place == Place::Home {
                    continue;
                }
                let mut spot = spot_at([100.0, 100.0]);
                let posture = pray(world, &valley, person, &mut spot);
                let fears = feeling(world, person) == Some(Feeling::Fear);
                assert_eq!(posture == Posture::Bowed, fears);
                match person.place {
                    Place::Shrine(_) if fears => {
                        assert!(spot.at[1] <= 100.0 - BEHIND_M, "{:?}", spot.at);
                    }
                    Place::Shrine(_) => assert_eq!(spot.at, [100.0, 100.0]),
                    _ => {
                        let far = distance(spot.at, valley.square);
                        assert_eq!(far >= FEARING_M.0 - 0.01, fears, "{far}");
                    }
                }
                if fears {
                    low += 1;
                } else {
                    upright += 1;
                }
            }
        }
        assert!(upright > 20, "{upright} trusting, {low} fearing");
    }
}
