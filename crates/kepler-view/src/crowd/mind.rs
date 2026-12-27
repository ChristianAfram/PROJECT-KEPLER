//! What goes on in a face and in a body that stands about: who has the word, who
//! is looked at, blinking, breath, wet cloth.
//!
//! The sim says that people keep company, not what is said. Who speaks when is
//! decoration.

use std::collections::BTreeMap;

use kepler_sim::people::Activity;
use kepler_sim::{PersonId, World};

use super::*;

/// Those nearer than this to each other talk, metres.
const EARSHOT_M: f32 = 3.7;
/// Seconds somebody keeps the word.
const WORD_S: f32 = 3.6;
/// Eyes and mouth above the ground for a grown figure of true size, metres.
const EYES_M: f32 = 1.58;
/// How fast heads and eyes turn, per second.
const HEAD_RATE: f32 = 4.5;
const EYE_RATE: f32 = 20.0;
/// A blink, and the time in which there is one, seconds.
const BLINK_S: f32 = 0.17;
const BETWEEN_S: f32 = 3.8;
/// How far the lids of an eye at rest are down, 0..1.
const LIDS: f32 = 0.14;
/// Seconds until rain has soaked through, and until the sun has dried it.
const SOAK_S: f32 = 25.0;

/// Rain as clothes take it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Sky {
    wet: f32,
    mud: f32,
}

impl Sky {
    pub(super) fn of(world: &World) -> Self {
        let weather = &world.weather;
        let falls = weather.rain_um_h as f32;
        let freezing = weather.temperature_c < 0.0;
        Self {
            wet: if falls > 0.0 && !freezing {
                (0.5 + falls / 4000.0).min(1.0)
            } else {
                0.0
            },
            mud: (0.2 + weather.rain_today_um as f32 / 9000.0).min(1.0),
        }
    }
}

/// What somebody has in mind this frame.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Mind {
    /// A point of the picture they look at.
    pub(super) look: Option<Vec3>,
    pub(super) speaks: bool,
    pub(super) glad: f32,
    pub(super) sky: Sky,
}

/// Children at play and friends together smile; the hungry do not.
pub(super) fn gladness(activity: Activity, pale: f32) -> f32 {
    let glad = match activity {
        Activity::Playing => 0.75,
        Activity::Socialising => 0.35,
        Activity::Resting | Activity::Eating => 0.12,
        _ => 0.0,
    };
    glad * (1.0 - pale)
}

/// What somebody in company does: has the word or listens, and to whom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Word {
    pub(super) speaks: bool,
    pub(super) at: [f32; 2],
    /// Height of the eyes looked into, metres.
    pub(super) high: f32,
}

#[derive(Default)]
pub(super) struct Talkers {
    clock: f32,
    words: BTreeMap<PersonId, Word>,
}

impl Talkers {
    /// Give the word to one in each knot of those who stand together.
    pub(super) fn listen(
        &mut self,
        dt: f32,
        standing: impl Iterator<Item = (PersonId, [f32; 2], f32)>,
    ) {
        self.clock += dt;
        self.words.clear();
        let mut all: Vec<_> = standing.collect();
        all.sort_by_key(|p| p.0);
        let mut taken = vec![false; all.len()];
        for first in 0..all.len() {
            if taken[first] {
                continue;
            }
            let knot: Vec<usize> = (first..all.len())
                .filter(|&i| !taken[i] && distance(all[i].1, all[first].1) < EARSHOT_M)
                .collect();
            for &i in &knot {
                taken[i] = true;
            }
            if knot.len() < 2 {
                continue;
            }
            // Every knot changes at times of its own.
            let key = all[first].0.0;
            let turn = (self.clock / WORD_S + jitter(key, 0, 61)) as i64;
            let speaker = (jitter(key, turn, 62) * knot.len() as f32) as usize % knot.len();
            for (n, &i) in knot.iter().enumerate() {
                let other = if n == speaker {
                    // To one, and then to another.
                    (speaker + 1 + (jitter(key, turn, 63) * (knot.len() - 1) as f32) as usize)
                        % knot.len()
                } else {
                    speaker
                };
                let (_, at, size) = all[knot[other]];
                let word = Word {
                    speaks: n == speaker,
                    at,
                    high: EYES_M * size,
                };
                self.words.insert(all[i].0, word);
            }
        }
    }

    pub(super) fn word(&self, id: PersonId) -> Option<Word> {
        self.words.get(&id).copied()
    }
}

/// How far the lids are down at this time of one's own clock.
fn blink(id: u32, clock: f32) -> f32 {
    let slot = (clock / BETWEEN_S).floor();
    let start = slot * BETWEEN_S + jitter(id, slot as i64, 64) * (BETWEEN_S - 2.0 * BLINK_S);
    let once = |start: f32| {
        let t = (clock - start) / BLINK_S;
        if (0.0..1.0).contains(&t) {
            (t * std::f32::consts::PI).sin().powf(0.6)
        } else {
            0.0
        }
    };
    // Sometimes twice.
    let again = jitter(id, slot as i64, 65) < 0.2;
    once(start).max(if again { once(start + 0.24) } else { 0.0 })
}

/// Where the eyes of somebody with nothing to look at go, aside and up.
fn wander(id: u32, clock: f32, wide: f32) -> Vec2 {
    let slot = (clock / 2.7).floor() as i64;
    let part = |salt| jitter(id, slot, salt) * 2.0 - 1.0;
    // Mostly ahead, now and then to the side, and rather down than up.
    Vec2::new(part(66).powi(3) * 0.9, -0.09 + 0.12 * part(67)) * wide
}

impl Motion {
    /// All of the body and the face for this frame.
    pub(super) fn live(
        &mut self,
        scene: &Scene,
        pose: &Pose,
        stands: &Transform,
        away: f32,
        dt: f32,
    ) {
        let dress = pose.dress;
        let frame = scene.figures.frame(dress.body);
        let (id, clock) = (dress.who, self.clock);
        let mut build = Build {
            wide: pose.size.x / pose.size.y,
            // Small children have large heads, tall men small ones.
            head: pose.size.y.powf(-0.55) * (1.0 + 0.05 * (chance(id, 70) - 0.5)),
            ..default()
        };
        let clip = self.moment.clip;
        let near = away < CLOSE_M;
        if near {
            let valley = scene.timeline.valley();
            let whole = stands.scale.y;
            const STEP_M: f32 = 0.3;
            let high = |way: Vec3| {
                let to = stands.translation + stands.rotation * way * STEP_M;
                (space::height(valley, to) - space::height(valley, stands.translation)) / STEP_M
            };
            let slope = Vec2::new(high(Vec3::NEG_Z), high(Vec3::X));
            build.slope = slope.map(f32::atan);
            let leg = frame.leg();
            let now = stance(clip, self.moment.phase, clock, &Manner::of(id, dress.age));
            build.ground = now
                .foot
                .map(|f| (f.x * leg * slope.y - f.z * leg * slope.x).clamp(-0.3, 0.3));
            let eyes = Vec3::Y * EYES_M * whole;
            let look = self.mind.look.map(|at| {
                let way = stands.rotation.inverse() * (at - stands.translation - eyes);
                Vec2::new((-way.x).atan2(-way.z), way.y.atan2(way.x.hypot(way.z)))
            });
            // Even who is spoken to looks away at times.
            let idle = wander(id, clock, if look.is_some() { 0.25 } else { 1.0 });
            let elsewhere = jitter(id, (clock / 1.9) as i64, 68) < 0.18;
            let wanted = look.filter(|_| !elsewhere).unwrap_or(idle);
            let ease = |rate: f32| {
                if dt > 0.0 {
                    1.0 - (-rate * dt).exp()
                } else {
                    1.0
                }
            };
            self.gaze = self.gaze.lerp(look.unwrap_or(idle), ease(HEAD_RATE));
            self.eyes = self.eyes.lerp(wanted, ease(EYE_RATE));
            self.heed += (clip.heed() - self.heed) * ease(HEAD_RATE);
            (build.gaze, build.eyes, build.heed) = (self.gaze, self.eyes, self.heed);
        }
        let manner = Manner::of(id, dress.age);
        let m = self.moment;
        let to = stance(m.clip, m.phase, clock, &manner);
        let from = if m.mix < 1.0 {
            stance(m.from, m.from_phase, clock, &manner)
        } else {
            to
        };
        // Slow out of one motion and slow into the next.
        let share = m.mix * m.mix * (3.0 - 2.0 * m.mix);

        let life = &mut self.life;
        life.before = life.now;
        life.now = solve(frame, &build, &from, &to, share);
        let mut set = |channel: usize, value: f32| life.does[channel - BLINK] = value;
        set(BLINK, LIDS.max(if near { blink(id, clock) } else { 0.0 }));
        let says = (clock * 11.0).sin() * 0.35 + (clock * 6.7).sin() * 0.35 + 0.3;
        let voice = f32::from(self.mind.speaks && m.clip == Clip::Talk);
        set(SPEAK, voice * says.max(0.0) * 0.7);
        let mood = 0.10 * (chance(id, 71) - 0.3);
        set(
            SMILE,
            (self.mind.glad * (0.4 + 0.6 * chance(id, 72)) + mood).clamp(0.0, 1.0),
        );
        set(
            BROWS,
            0.35 * voice * (clock * 2.1).sin() + 0.25 * (chance(id, 73) - 0.2),
        );
        // Into the wind, the rain or the sun.
        set(SQUINT, 0.12 + 0.35 * self.mind.sky.wet + 0.2 * dress.sun);
        for s in 0..2 {
            set(GRIP[s], from.grip[s] + (to.grip[s] - from.grip[s]) * share);
        }
        let soak = if dt > 0.0 {
            (dt / SOAK_S).min(1.0)
        } else {
            1.0
        };
        life.wet += (self.mind.sky.wet - life.wet) * soak;
        life.mud = self.mind.sky.mud * (0.4 + 0.6 * chance(id, 74));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_has_the_word_and_the_others_look_at_them() {
        let mut talkers = Talkers::default();
        let knot = [
            (PersonId(1), [0.0, 0.0], 1.0),
            (PersonId(2), [1.5, 0.0], 1.0),
            (PersonId(3), [0.0, 2.0], 0.9),
            (PersonId(9), [80.0, 0.0], 1.0),
        ];
        let mut spoke = std::collections::BTreeSet::new();
        for _ in 0..400 {
            talkers.listen(0.1, knot.into_iter());
            assert_eq!(talkers.word(PersonId(9)), None, "nobody talks to the air");
            let words: Vec<_> = (1..4)
                .map(|n| (n, talkers.word(PersonId(n)).expect("in company")))
                .collect();
            let mut speakers = words.iter().filter(|(_, w)| w.speaks);
            let (speaker, _) = speakers.next().expect("somebody speaks");
            assert!(speakers.next().is_none());
            spoke.insert(*speaker);
            let at = knot[*speaker as usize - 1].1;
            for (n, word) in &words {
                assert_eq!(word.at == at, n != speaker);
            }
        }
        assert_eq!(spoke.len(), 3, "all come to speak");
    }

    #[test]
    fn eyes_blink_often_and_not_all_at_once() {
        let closed = |id| {
            (0..6000)
                .map(|t| blink(id, t as f32 * 0.02) > 0.5)
                .collect::<Vec<_>>()
        };
        let (a, b) = (closed(1), closed(2));
        for one in [&a, &b] {
            let share = one.iter().filter(|c| **c).count() as f32 / one.len() as f32;
            assert!((0.01..0.08).contains(&share), "{share}");
        }
        let both = a.iter().zip(&b).filter(|(a, b)| **a && **b).count();
        assert!(both < a.iter().filter(|c| **c).count() / 3);
    }
}
