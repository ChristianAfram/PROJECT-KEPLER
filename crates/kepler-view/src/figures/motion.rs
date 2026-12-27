//! What people do with their bodies: every motion as a [`Stance`] at a moment.
//!
//! A motion is the same for all; the [`Manner`] is one's own. It says how
//! somebody holds their back, swings their arms and keeps their hands, so that
//! no two stand or walk alike. Idling follows a clock of one's own and never
//! comes round to the same thing at the same time as a neighbour's.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;

use super::skeleton::{Hold, Stance, pitch, roll, yaw};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clip {
    Stand,
    /// Has the word, among others.
    Talk,
    Listen,
    Walk,
    Run,
    Hoe,
    Chop,
    Hammer,
    Sit,
    /// On the ground, legs crossed.
    Settle,
    Play,
    /// A child busy with something on the ground.
    Crouch,
    Weak,
    Kneel,
    Bow,
    Sow,
    Fish,
    /// On a staff, watching the herd.
    Lean,
    /// Home from work with a full basket.
    Carry,
}

/// All of them.
pub const CLIPS: [Clip; 19] = [
    Clip::Stand,
    Clip::Talk,
    Clip::Listen,
    Clip::Walk,
    Clip::Run,
    Clip::Hoe,
    Clip::Chop,
    Clip::Hammer,
    Clip::Sit,
    Clip::Settle,
    Clip::Play,
    Clip::Crouch,
    Clip::Weak,
    Clip::Kneel,
    Clip::Bow,
    Clip::Sow,
    Clip::Fish,
    Clip::Lean,
    Clip::Carry,
];

impl Clip {
    /// Seconds one round takes, for motions that stay in place.
    pub fn seconds(self) -> f32 {
        match self {
            Clip::Hoe => 2.6,
            Clip::Chop => 2.9,
            Clip::Hammer => 1.2,
            Clip::Sow => 2.4,
            Clip::Play => 0.8,
            Clip::Walk | Clip::Run | Clip::Weak | Clip::Carry => 1.0,
            _ => 9.0,
        }
    }

    /// Metres of ground one round covers, for a figure of true size.
    pub fn stride(self) -> Option<f32> {
        // Legs of a grown figure are about 0.86 m.
        match self {
            Clip::Walk => Some(STRIDE.0 * 0.86),
            Clip::Run => Some(STRIDE.1 * 0.86),
            Clip::Weak => Some(STRIDE.2 * 0.86),
            Clip::Carry => Some(STRIDE.3 * 0.86),
            _ => None,
        }
    }

    /// Which of the things in `props()` of `scripts/people.py` belongs to it.
    pub fn prop(self) -> Option<usize> {
        match self {
            Clip::Hoe => Some(0),
            Clip::Chop => Some(1),
            Clip::Hammer => Some(2),
            Clip::Sit => Some(3),
            Clip::Lean => Some(4),
            Clip::Fish => Some(5),
            Clip::Sow | Clip::Carry => Some(6),
            _ => None,
        }
    }

    /// Whether they are free to look about, 0..1.
    pub fn heed(self) -> f32 {
        match self {
            Clip::Stand | Clip::Talk | Clip::Listen | Clip::Sit | Clip::Settle | Clip::Lean => 0.85,
            Clip::Walk | Clip::Carry | Clip::Fish => 0.6,
            Clip::Crouch | Clip::Sow | Clip::Play => 0.4,
            _ => 0.0,
        }
    }
}

/// Rounds of walk, run, weak and laden walk in lengths of leg.
const STRIDE: (f32, f32, f32, f32) = (1.5, 2.6, 0.8, 1.3);

/// A pose: how far through a motion, 0..1, and what it comes out of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    pub clip: Clip,
    pub phase: f32,
    pub from: Clip,
    pub from_phase: f32,
    /// 0 is all `from`, 1 all `clip`.
    pub mix: f32,
}

impl Moment {
    pub fn new(clip: Clip, phase: f32) -> Self {
        Self {
            clip,
            phase,
            from: clip,
            from_phase: phase,
            mix: 1.0,
        }
    }
}

/// One's own way of moving, which stays the same for life but for age.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Manner {
    pub seed: u32,
    /// How bent the back is, radians.
    pub stoop: f32,
    /// How far the arms swing and how lively the hands are, about 1.
    pub lively: f32,
    /// Feet apart, about 1.
    pub broad: f32,
    /// Slower for the old, about 1.
    pub pace: f32,
}

/// A number in 0..1 that depends on nothing but its arguments.
fn chance(seed: u32, a: i32, salt: u32) -> f32 {
    let mut h = seed.wrapping_mul(0x9E37_79B1) ^ (a as u32).wrapping_mul(0x85EB_CA77) ^ salt;
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) >> 8) as f32 / (1u32 << 24) as f32
}

impl Manner {
    pub fn of(seed: u32, age: f32) -> Self {
        let vary = |salt| chance(seed, 0, salt) * 2.0 - 1.0;
        let old = ((age - 52.0) / 26.0).clamp(0.0, 1.0);
        let young = ((14.0 - age) / 10.0).clamp(0.0, 1.0);
        Self {
            seed,
            stoop: 0.045 + 0.055 * vary(1) + old * (0.20 + 0.14 * vary(2)) - 0.03 * young,
            lively: (1.0 + 0.35 * vary(3)) * (1.0 - 0.45 * old),
            broad: 1.0 + 0.22 * vary(4),
            pace: (1.0 + 0.09 * vary(5)) * (1.0 - 0.30 * old),
        }
    }
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mirrored(v: Vec3) -> Vec3 {
    Vec3::new(-v.x, v.y, v.z)
}

/// The ways to keep one's hands while standing: hand, elbow, fingers and grip of
/// the left one; the right does the same or a way of its own.
const HANDS: [(Vec3, Vec3, Option<Vec3>, f32); 6] = [
    // Hanging.
    (
        Vec3::new(-0.15, -0.955, -0.09),
        Vec3::new(-0.5, -0.2, 1.0),
        None,
        0.12,
    ),
    // On the hip.
    (
        Vec3::new(-0.07, -0.715, -0.10),
        Vec3::new(-1.0, 0.0, 0.42),
        Some(Vec3::new(0.62, -0.55, -0.45)),
        0.45,
    ),
    // Before the belly.
    (
        Vec3::new(0.27, -0.775, -0.42),
        Vec3::new(-0.8, -0.5, 0.35),
        Some(Vec3::new(0.85, -0.45, -0.15)),
        0.40,
    ),
    // Behind the back.
    (
        Vec3::new(0.18, -0.80, 0.34),
        Vec3::new(-1.0, 0.0, 0.25),
        Some(Vec3::new(0.80, -0.60, 0.05)),
        0.45,
    ),
    // Folded over the breast.
    (
        Vec3::new(0.33, -0.44, -0.50),
        Vec3::new(-0.7, -0.75, -0.05),
        Some(Vec3::new(0.95, 0.22, 0.05)),
        0.20,
    ),
    // At the belt.
    (
        Vec3::new(0.09, -0.735, -0.37),
        Vec3::new(-1.0, -0.1, 0.45),
        Some(Vec3::new(0.45, -0.85, -0.10)),
        0.55,
    ),
];
/// Seconds they are kept so, from and to, and how long changing takes.
const KEPT_S: (f32, f32) = (9.0, 21.0);
const CHANGE_S: f32 = 1.3;

/// Which stretch of time `clock` is in, for somebody who changes every so often,
/// and how far the change into it is.
fn turn_of(seed: u32, clock: f32, every: (f32, f32), change: f32) -> (i32, f32) {
    let long = every.0 + (every.1 - every.0) * chance(seed, 0, 71);
    let at = clock / long + chance(seed, 0, 72);
    let slot = at.floor();
    (slot as i32, smooth(0.0, change, (at - slot) * long))
}

fn keep_hands(p: &mut Stance, m: &Manner, clock: f32) {
    let (slot, done) = turn_of(m.seed, clock, KEPT_S, CHANGE_S);
    let way = |slot: i32, s: usize| {
        let both = chance(m.seed, slot, 73);
        // Everybody has two or three ways and comes back to them.
        let own = (chance(m.seed, (both * 3.0) as i32, 74) * 5.99) as usize;
        match (own, s) {
            // One hand only on the hip or at the belt, now and then.
            (1 | 5, 0) if chance(m.seed, slot, 75) < 0.5 => 0,
            _ => own,
        }
    };
    for s in 0..2 {
        let (a, b) = (HANDS[way(slot - 1, s)], HANDS[way(slot, s)]);
        let flip = |v: Vec3| if s == 0 { v } else { mirrored(v) };
        let mut hand = a.0.lerp(b.0, done);
        // Folded arms and clasped hands lie on each other.
        if s == 1 && hand.x > 0.15 {
            hand += Vec3::new(0.0, 0.035, 0.055 * hand.z.signum());
        }
        // Through the air in between, not through the coat.
        hand.z -= 0.10 * (PI * done).sin() * f32::from(way(slot - 1, s) != way(slot, s));
        p.hand[s] = flip(hand);
        p.elbow[s] = flip(a.1.lerp(b.1, done));
        let fore = |v: Option<Vec3>, hand: Vec3| v.unwrap_or(hand + Vec3::new(0.0, -0.3, -0.25));
        p.fingers[s] = Some(flip(fore(a.2, a.0).lerp(fore(b.2, b.0), done)));
        p.grip[s] = a.3 + (b.3 - a.3) * done;
    }
}

/// Weight on one leg and then on the other.
fn stand(m: &Manner, clock: f32) -> Stance {
    let mut p = Stance::default();
    let (slot, done) = turn_of(m.seed ^ 0x5bd1, clock, (6.0, 13.0), 1.6);
    let lean = |slot: i32| {
        let side = if chance(m.seed, slot, 81) < 0.5 {
            -1.0
        } else {
            1.0
        };
        side * (0.35 + 0.65 * chance(m.seed, slot, 82))
    };
    let on = lean(slot - 1) + (lean(slot) - lean(slot - 1)) * done;
    // Nobody stands like a post.
    let sway = 0.10 * (clock * 0.83).sin() + 0.07 * (clock * 1.31 + 1.0).sin();
    let weight = on + sway;
    p.side = 0.048 * weight;
    p.drop = 0.008 + 0.012 * weight.abs();
    p.hips = roll(0.065 * weight) * yaw(0.07 * weight);
    p.spine = roll(-0.095 * weight) * yaw(-0.05 * weight);
    p.head = roll(0.045 * weight);
    let wide = 0.115 * m.broad;
    // The free foot stands out and ahead.
    let free = |s: f32| (s * -weight).max(0.0);
    p.foot = [
        Vec3::new(-wide - 0.03 * free(-1.0), 0.0, -0.09 * free(-1.0)),
        Vec3::new(wide + 0.03 * free(1.0), 0.0, -0.09 * free(1.0)),
    ];
    p.knee = [Vec3::new(-0.28, 0.0, -1.0), Vec3::new(0.28, 0.0, -1.0)];
    p
}

fn gait(t: f32, stride: f32, stance: f32, lift: f32, run: f32, m: &Manner) -> Stance {
    let mut p = Stance::default();
    for (s, off) in [(0, 0.0), (1, 0.5)] {
        let u = (t + off).fract();
        let half = stride * stance / 2.0;
        let x = if s == 0 { -0.075 } else { 0.075 } * m.broad;
        let strike = 0.32 * (1.0 - run);
        let (y, z, tilt) = if u < stance {
            let v = u / stance;
            let tilt = -strike * (1.0 - smooth(0.0, 0.18, v)) + 0.75 * smooth(0.68, 1.0, v);
            (0.0, -half + 2.0 * half * v, tilt)
        } else {
            let v = (u - stance) / (1.0 - stance);
            let e = v * v * (3.0 - 2.0 * v);
            let y = lift * (PI * v).sin() * (1.0 - 0.35 * v)
                + run * 0.28 * (PI * (v * 1.4).min(1.0)).sin();
            let tilt = 0.75 * (1.0 - smooth(0.0, 0.45, v)) - strike * smooth(0.6, 1.0, v);
            (y, half - 2.0 * half * e, tilt)
        };
        p.foot[s] = Vec3::new(x, y, z);
        p.tilt[s] = tilt;
    }
    let w = TAU * t;
    let swing = w.cos();
    p.drop = 0.035 + 0.018 * (2.0 * w - 0.5).cos() + 0.06 * run;
    p.side = -0.018 * w.sin() * m.broad;
    p.hips = yaw(0.09 * swing) * roll(0.035 * w.sin() * m.broad) * pitch(0.03 + 0.12 * run);
    p.spine = yaw(-0.20 * swing * m.lively) * pitch(0.02 + 0.10 * run);
    p.head = yaw(0.10 * swing) * pitch(-0.02 - 0.10 * run);
    let far = 0.36 * m.lively + 0.5 * run;
    for (s, sign) in [(0, 1.0), (1, -1.0)] {
        // One arm always swings a little farther.
        let own = 1.0 + 0.25 * sign * (chance(m.seed, 0, 91) - 0.5);
        let a = -sign * swing * far * own;
        let up = 0.16 + 0.95 * run + 0.12 * a.max(0.0);
        p.hand[s] = Vec3::new(
            -sign * 0.14 * (1.0 + 0.2 * run),
            -a.cos() * (0.96 - 0.30 * run) + up * 0.12,
            -a.sin() * 0.9 - 0.10 - 0.22 * run,
        );
        p.elbow[s] = Vec3::new(-sign * 0.35, -0.3, 1.0);
        p.grip[s] = 0.15 + 0.6 * run;
    }
    p
}

/// Both hands on a shaft that rises by `angle` ahead of the right one, the left
/// `gap` further along.
fn tool(p: &mut Stance, right: Vec3, angle: f32, gap: f32) {
    p.hold = Hold::Both;
    p.place[1] = Some(right);
    p.place[0] = Some(right + gap * Vec3::new(-0.12, angle.sin(), -angle.cos()));
    p.elbow = [Vec3::new(-0.8, -0.7, 0.4), Vec3::new(0.8, -0.7, 0.4)];
    p.grip = [1.0; 2];
}

/// 0 raised to 1 struck: slow up, a short wait, fast down.
fn stroke(t: f32) -> f32 {
    const UP: f32 = 0.58;
    if t < UP {
        1.0 - smooth(0.0, UP * 0.85, t)
    } else {
        smooth(UP + 0.02, UP + 0.17, t)
    }
}

/// Hands that go with words: each phrase another way.
fn gestures(p: &mut Stance, m: &Manner, clock: f32) {
    let (slot, done) = turn_of(m.seed ^ 0x33, clock, (2.2, 4.0), 0.55);
    let raised = |slot: i32, s: usize| {
        let which = chance(m.seed, slot, 95);
        let both = which > 0.72;
        let mine = if s == 1 { which < 0.62 } else { which < 0.12 };
        f32::from(both || mine) * (0.55 + 0.45 * chance(m.seed, slot, 96))
    };
    for s in 0..2 {
        let up = (raised(slot - 1, s) + (raised(slot, s) - raised(slot - 1, s)) * done) * m.lively;
        let up = up.clamp(0.0, 1.1);
        let beat = (clock * 5.1 + s as f32).sin() * 0.6 + (clock * 8.3).sin() * 0.4;
        let round = (clock * 2.3 + s as f32 * 1.7).sin();
        let sign = if s == 0 { 1.0 } else { -1.0 };
        let hand = Vec3::new(
            sign * (0.02 + 0.10 * round),
            -0.60 + 0.12 * up + 0.030 * beat,
            -0.56 - 0.05 * round,
        );
        p.hand[s] = p.hand[s].lerp(hand, up.min(1.0));
        p.elbow[s] = p.elbow[s].lerp(Vec3::new(-sign * 0.55, -0.9, 0.35), up.min(1.0));
        // Palm open and up, or cutting the air.
        let open = Vec3::new(sign * 0.25, 0.25 + 0.30 * beat, -0.95);
        let now = p.fingers[s].unwrap_or(Vec3::NEG_Y);
        p.fingers[s] = Some(now.lerp(open, up.min(1.0)));
        p.grip[s] *= 1.0 - up.min(1.0) * 0.8;
    }
    p.head = p.head * pitch(0.05 * (clock * 3.1).sin()) * yaw(0.06 * (clock * 1.7).sin());
    p.spine *= yaw(0.05 * (clock * 1.1).sin()) * pitch(0.03);
}

/// The stance at `phase` of a motion, for somebody whose own clock says `clock`
/// seconds.
pub fn stance(clip: Clip, phase: f32, clock: f32, m: &Manner) -> Stance {
    let t = phase;
    let w = TAU * t;
    let mut bent = m.stoop;
    let mut p = match clip {
        Clip::Walk => gait(t, STRIDE.0, 0.61, 0.055, 0.0, m),
        Clip::Run => gait(t, STRIDE.1, 0.38, 0.10, 1.0, m),
        Clip::Weak => {
            bent += 0.34;
            let mut p = gait(t, STRIDE.2, 0.70, 0.025, 0.0, m);
            p.drop += 0.02;
            // Arms held to the body.
            p.hand[0] = p.hand[0].lerp(Vec3::new(0.25, -0.74, -0.42), 0.8);
            p
        }
        Clip::Carry => {
            let mut p = gait(t, STRIDE.3, 0.63, 0.05, 0.0, m);
            hug(&mut p, 1.10 + 0.012 * (2.0 * w).cos(), -0.40);
            p.spine = pitch(-0.09) * yaw(-0.05 * w.cos());
            p
        }
        Clip::Stand => {
            let mut p = stand(m, clock);
            keep_hands(&mut p, m, clock);
            p
        }
        Clip::Listen => {
            let mut p = stand(m, clock);
            keep_hands(&mut p, m, clock);
            // A nod now and then.
            let (slot, _) = turn_of(m.seed ^ 0x77, clock, (2.5, 4.5), 1.0);
            let nods = f32::from(chance(m.seed, slot, 97) < 0.45);
            p.head *= pitch(0.03 + 0.075 * nods * (clock * 6.5).sin().max(0.0));
            p.spine *= pitch(0.02);
            p
        }
        Clip::Talk => {
            let mut p = stand(m, clock);
            keep_hands(&mut p, m, clock);
            gestures(&mut p, m, clock);
            p
        }
        Clip::Hoe => {
            let s = stroke(t);
            let mut p = Stance {
                drop: 0.10 + 0.05 * s,
                shift: 0.02,
                spine: pitch(0.30 + 0.42 * s) * yaw(0.18),
                hips: pitch(0.14 + 0.16 * s),
                head: pitch(-0.12 + 0.05 * s),
                ..working()
            };
            let right = Vec3::new(0.15, 1.0 - 0.05 * s, -0.30 - 0.06 * s);
            tool(&mut p, right, 0.65 - 1.47 * s, 0.42);
            p
        }
        Clip::Chop => {
            let s = stroke(t);
            let mut p = Stance {
                drop: 0.06 + 0.13 * s,
                shift: 0.02,
                spine: pitch(-0.10 + 0.72 * s) * yaw(0.55 * (1.0 - s) - 0.06),
                hips: pitch(0.05 + 0.28 * s) * yaw(0.20 * (1.0 - s)),
                head: pitch(-0.02 - 0.12 * s) * yaw(-0.30 * (1.0 - s)),
                ..working()
            };
            let right = Vec3::new(0.12 - 0.08 * s, 1.38 - 0.60 * s, -0.36 - 0.22 * s);
            tool(&mut p, right, 1.9 - 2.2 * s, 0.28);
            p
        }
        Clip::Hammer => {
            let s = stroke(t);
            Stance {
                drop: 0.05,
                hold: Hold::Right,
                spine: pitch(0.30 + 0.10 * s) * yaw(0.10 * (1.0 - s)),
                head: pitch(-0.02),
                hand: [
                    Vec3::new(0.16, -0.52, -0.62),
                    Vec3::new(0.02, 0.10 - 0.52 * s, -0.50 - 0.20 * s),
                ],
                elbow: [Vec3::new(-0.6, -0.6, 0.5), Vec3::new(0.9, -0.6, 0.5)],
                grip: [0.8, 1.0],
                ..working()
            }
        }
        Clip::Sit => sit(m, clock),
        Clip::Settle => {
            let calm = 0.03 * (clock * 0.7).sin();
            bent += 0.10;
            Stance {
                drop: 0.845,
                hips: pitch(-0.18),
                spine: pitch(0.30 + calm),
                head: pitch(-0.16) * yaw(0.15 * (clock * 0.4).sin()),
                foot: [Vec3::new(0.10, 0.03, -0.30), Vec3::new(-0.10, 0.02, -0.42)],
                tilt: [0.5, 0.5],
                knee: [Vec3::new(-1.0, 0.30, -0.35), Vec3::new(1.0, 0.30, -0.35)],
                hand: [
                    Vec3::new(-0.02, -0.62, -0.52),
                    Vec3::new(0.02, -0.63, -0.50),
                ],
                elbow: [Vec3::new(-0.9, -0.2, 0.5), Vec3::new(0.9, -0.2, 0.5)],
                grip: [0.3; 2],
                ..default()
            }
        }
        Clip::Crouch => {
            let busy = (clock * 3.3).sin();
            Stance {
                drop: 0.66,
                shift: 0.12,
                hips: pitch(0.28),
                spine: pitch(0.52 + 0.04 * (clock * 0.9).sin()),
                head: pitch(0.05),
                foot: [Vec3::new(-0.17, 0.0, -0.10), Vec3::new(0.16, 0.0, 0.10)],
                tilt: [0.0, 0.75],
                knee: [Vec3::new(-0.45, 0.2, -1.0), Vec3::new(0.40, 0.1, -1.0)],
                place: [
                    Some(Vec3::new(-0.10 + 0.03 * busy, 0.13, -0.52)),
                    Some(Vec3::new(
                        0.13 - 0.05 * busy,
                        0.12 + 0.03 * busy.abs(),
                        -0.55,
                    )),
                ],
                elbow: [Vec3::new(-0.8, -0.2, 0.6), Vec3::new(0.8, -0.2, 0.6)],
                grip: [0.5, 0.6],
                ..default()
            }
        }
        Clip::Kneel => {
            let calm = 0.015 * (clock * 0.9).sin();
            let mut p = kneel(0.455);
            p.spine = pitch(0.05 + calm);
            p.head = pitch(0.30 + calm);
            // Palms together before the breast.
            p.hand = [
                Vec3::new(0.32, -0.42, -0.52),
                Vec3::new(-0.32, -0.42, -0.52),
            ];
            p.elbow = [Vec3::new(-0.8, -0.8, 0.2), Vec3::new(0.8, -0.8, 0.2)];
            let up = Vec3::new(0.0, 0.85, -0.45);
            p.fingers = [Some(up), Some(up)];
            p
        }
        Clip::Bow => {
            let calm = 0.03 * (clock * 0.8).sin();
            let mut p = kneel(0.66);
            p.shift = 0.16;
            p.hips = pitch(0.62);
            p.spine = pitch(0.72 + calm);
            p.head = pitch(0.30);
            p.place = [
                Some(Vec3::new(-0.13, 0.07, -0.70)),
                Some(Vec3::new(0.13, 0.07, -0.70)),
            ];
            p.elbow = [Vec3::new(-0.8, 0.0, 0.7), Vec3::new(0.8, 0.0, 0.7)];
            let flat = Vec3::new(0.0, 0.55, -0.80);
            p.fingers = [Some(flat), Some(flat)];
            p
        }
        Clip::Sow => {
            let mut p = Stance {
                drop: 0.03,
                hold: Hold::Between,
                ..working()
            };
            // The basket stays on the left arm; the right hand goes in and out.
            let throw = smooth(0.30, 0.62, t) * (1.0 - smooth(0.70, 1.0, t));
            p.spine = yaw(0.25 - 0.55 * throw) * pitch(0.08);
            p.place[0] = Some(Vec3::new(-0.24, 1.06, -0.24));
            p.hand[1] = Vec3::new(-0.34, -0.60, -0.45).lerp(Vec3::new(0.62, -0.42, -0.50), throw);
            p.elbow = [Vec3::new(-1.0, -0.5, 0.3), Vec3::new(0.7, -0.7, 0.4)];
            p.grip = [0.9, 0.9 - 0.8 * throw];
            p
        }
        Clip::Fish => {
            let mut p = stand(m, clock * 0.6);
            let pull = smooth(0.80, 0.85, t) * (1.0 - smooth(0.88, 0.97, t));
            tool(
                &mut p,
                Vec3::new(0.10, 1.03, -0.20),
                0.50 + 0.35 * pull,
                0.26,
            );
            p.spine *= pitch(0.06 - 0.12 * pull);
            p
        }
        Clip::Lean => {
            let mut p = stand(m, clock);
            keep_hands(&mut p, m, clock);
            p.hold = Hold::Staff;
            p.place[1] = Some(Vec3::new(0.27, 1.18, -0.30));
            p.elbow[1] = Vec3::new(0.7, -0.8, 0.3);
            p.fingers[1] = Some(Vec3::new(-0.75, 0.15, -0.60));
            p.grip[1] = 0.95;
            if chance(m.seed, 0, 98) < 0.4 {
                // Both hands on top of it.
                p.place[0] = Some(Vec3::new(0.17, 1.21, -0.32));
                p.elbow[0] = Vec3::new(-0.7, -0.8, 0.2);
                p.fingers[0] = Some(Vec3::new(0.85, 0.05, -0.50));
                p.grip[0] = 0.5;
            }
            p.side += 0.02;
            p.spine *= pitch(0.05) * roll(-0.03);
            p
        }
        Clip::Play => {
            let mut p = gait(t, 1.3, 0.46, 0.12, 0.45, m);
            p.drop -= 0.06 + 0.09 * w.sin().abs();
            for (s, x) in [(0, -1.0), (1, 1.0)] {
                p.hand[s] += Vec3::new(0.22 * x, 0.18 + 0.12 * (2.0 * w).sin(), 0.0) * m.lively;
                p.foot[s].y += 0.09 * w.sin().abs();
            }
            p
        }
    };
    p.breath = (clock * TAU / (4.1 * m.pace)).sin();
    // A back bent by the years; the head comes up again to see.
    p.spine *= pitch(bent + 0.008 * p.breath);
    p.head = pitch(-0.62 * bent) * p.head;
    p
}

fn working() -> Stance {
    Stance {
        foot: [Vec3::new(-0.17, 0.0, -0.20), Vec3::new(0.17, 0.0, 0.18)],
        knee: [Vec3::new(-0.25, 0.0, -1.0), Vec3::new(0.35, 0.0, -1.0)],
        ..default()
    }
}

/// Something held before the body with both arms.
fn hug(p: &mut Stance, high: f32, ahead: f32) {
    p.hold = Hold::Between;
    p.place = [
        Some(Vec3::new(-0.20, high, ahead)),
        Some(Vec3::new(0.20, high, ahead)),
    ];
    p.elbow = [Vec3::new(-0.6, -0.9, 0.4), Vec3::new(0.6, -0.9, 0.4)];
    let along = Vec3::new(0.0, 0.1, -1.0);
    p.fingers = [Some(along), Some(along)];
    p.grip = [0.8; 2];
}

fn kneel(drop: f32) -> Stance {
    Stance {
        drop,
        foot: [Vec3::new(-0.10, 0.004, 0.40), Vec3::new(0.10, 0.004, 0.38)],
        tilt: [1.25, 1.25],
        knee: [Vec3::new(-0.12, -1.0, -0.8), Vec3::new(0.12, -1.0, -0.8)],
        ..default()
    }
}

/// On a stool.
fn sit(m: &Manner, clock: f32) -> Stance {
    let mut p = Stance {
        drop: 0.50,
        shift: 0.10,
        hips: pitch(-0.02),
        foot: [Vec3::new(-0.17, 0.0, -0.40), Vec3::new(0.17, 0.0, -0.44)],
        knee: [Vec3::new(-0.30, 0.3, -1.0), Vec3::new(0.30, 0.3, -1.0)],
        grip: [0.3; 2],
        ..default()
    };
    let calm = 0.04 * (clock * 0.45).sin();
    let one = chance(m.seed, 0, 99);
    if one < 0.35 {
        // Elbows on the knees, hands between them.
        p.spine = pitch(0.62 + calm);
        p.hips = pitch(0.10);
        p.head = pitch(-0.30);
        p.place = [
            Some(Vec3::new(-0.05, 0.56, -0.60)),
            Some(Vec3::new(0.05, 0.60, -0.58)),
        ];
        p.elbow = [Vec3::new(-0.9, -0.5, 0.1), Vec3::new(0.9, -0.5, 0.1)];
        p.grip = [0.45; 2];
    } else if one < 0.7 {
        // Hands on the thighs, one leg stretched.
        p.spine = pitch(0.18 + calm);
        p.head = pitch(-0.06);
        p.hand = [
            Vec3::new(0.06, -0.66, -0.50),
            Vec3::new(-0.03, -0.64, -0.54),
        ];
        p.elbow = [Vec3::new(-0.8, 0.0, 0.7), Vec3::new(0.8, 0.0, 0.7)];
        p.foot[1].z = -0.62;
        p.tilt[1] = -0.20;
    } else {
        // Hands in the lap.
        p.spine = pitch(0.10 + calm) * yaw(0.08);
        p.head = pitch(-0.02);
        p.hand = [
            Vec3::new(0.28, -0.76, -0.46),
            Vec3::new(-0.24, -0.73, -0.50),
        ];
        p.elbow = [Vec3::new(-0.8, -0.3, 0.4), Vec3::new(0.8, -0.3, 0.4)];
        p.foot = [Vec3::new(-0.10, 0.0, -0.36), Vec3::new(0.11, 0.0, -0.42)];
    }
    p
}
