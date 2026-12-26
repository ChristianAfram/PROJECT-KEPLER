//! From how somebody holds themself to where every bone is.
//!
//! A [`Stance`] says it in lengths of leg and arm, so that one motion fits a
//! tall man and a small girl alike. The feet come last, by solving the legs, so
//! that soles stay where the ground is whatever the rest does.

use std::array::from_fn;

use bevy::prelude::*;

/// The bones of the rig, the two eyes, and after them the thing in hand.
pub const BONES: usize = 24;
pub const RIGID: usize = BONES + 1;

const PELVIS: usize = 0;
const SPINE: [usize; 3] = [1, 2, 3];
const CHEST: usize = 3;
const NECK: usize = 4;
pub const HEAD: usize = 5;
/// Collar bone, upper arm, forearm and hand, left and right.
const ARM: [[usize; 4]; 2] = [[6, 7, 8, 9], [10, 11, 12, 13]];
/// Thigh, calf, foot and ball.
const LEG: [[usize; 4]; 2] = [[14, 15, 16, 17], [18, 19, 20, 21]];
const EYES: [usize; 2] = [22, 23];

/// Farthest the head turns from the chest and the eyes from the head, radians:
/// sideways, then up and down.
const HEAD_REACH: Vec2 = Vec2::new(1.15, 0.55);
const EYE_REACH: Vec2 = Vec2::new(0.42, 0.28);
/// The fist closes this far along from wrist to fingertip.
const FIST: f32 = 0.8;
/// Steepest a sole follows the ground, radians.
const SOLE_TURN: f32 = 0.45;

/// Where a figure's joints rest, metres, in its own axes: x right, y up, facing
/// -z. It rests standing with its arms down.
#[derive(Clone, Debug)]
pub struct Frame {
    pub joint: [Vec3; BONES],
    /// Fingertips, left and right.
    pub tip: [Vec3; 2],
    /// Head and hands against those of the grown man, for the shared shapes.
    pub head: f32,
    pub hand: f32,
    pub height: f32,
    /// Which pieces of clothing it has, as bits.
    pub pieces: u32,
}

impl Frame {
    /// The length all of a [`Stance`] is told in.
    pub fn leg(&self) -> f32 {
        self.joint[LEG[0][0]].y
    }
}

/// What the hands hold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hold {
    #[default]
    Nothing,
    /// A shaft through both fists.
    Both,
    /// One that rises from the right fist.
    Right,
    /// Upright on the ground beside, in the right fist.
    Staff,
    /// Between both hands.
    Between,
    /// Stands on the ground by itself.
    Ground,
}

/// How somebody holds themself; lengths in legs, hands in arms from the shoulder.
#[derive(Clone, Copy, Debug)]
pub struct Stance {
    /// Hips lower, further forward (-) and aside than at rest.
    pub drop: f32,
    pub shift: f32,
    pub side: f32,
    pub hips: Quat,
    /// Shared by three joints.
    pub spine: Quat,
    pub head: Quat,
    pub foot: [Vec3; 2],
    /// Toes down is positive, radians.
    pub tilt: [f32; 2],
    /// Which way the knees point.
    pub knee: [Vec3; 2],
    pub hand: [Vec3; 2],
    pub elbow: [Vec3; 2],
    /// Hands at fixed places instead, in legs from the ground.
    pub place: [Option<Vec3>; 2],
    /// Where the fingers point, else on from the forearm.
    pub fingers: [Option<Vec3>; 2],
    /// 0 loose, 1 a fist.
    pub grip: [f32; 2],
    pub hold: Hold,
    /// 0..1, lungs full.
    pub breath: f32,
}

impl Default for Stance {
    fn default() -> Self {
        Self {
            drop: 0.0,
            shift: 0.0,
            side: 0.0,
            hips: Quat::IDENTITY,
            spine: Quat::IDENTITY,
            head: Quat::IDENTITY,
            foot: [Vec3::new(-0.115, 0.0, 0.0), Vec3::new(0.115, 0.0, 0.0)],
            tilt: [0.0; 2],
            knee: [Vec3::new(-0.12, 0.0, -1.0), Vec3::new(0.12, 0.0, -1.0)],
            hand: [
                Vec3::new(-0.15, -0.955, -0.09),
                Vec3::new(0.15, -0.955, -0.09),
            ],
            elbow: [Vec3::new(-0.5, -0.2, 1.0), Vec3::new(0.5, -0.2, 1.0)],
            place: [None; 2],
            fingers: [None; 2],
            grip: [0.0; 2],
            hold: Hold::Nothing,
            breath: 0.0,
        }
    }
}

/// Positive leans forward.
pub fn pitch(a: f32) -> Quat {
    Quat::from_rotation_x(-a)
}

pub fn yaw(a: f32) -> Quat {
    Quat::from_rotation_y(a)
}

pub fn roll(a: f32) -> Quat {
    Quat::from_rotation_z(a)
}

/// Which way and how far a direction lies from straight ahead: sideways, up.
fn angles(d: Vec3) -> Vec2 {
    Vec2::new((-d.x).atan2(-d.z), d.y.atan2(d.x.hypot(d.z)))
}

/// The person around the bones: what does not come from the motion.
#[derive(Clone, Copy, Debug)]
pub struct Build {
    /// Width against the figure's own, but not of the head.
    pub wide: f32,
    /// Size of the head against the figure's own.
    pub head: f32,
    /// Ground under each foot against that under the middle, metres.
    pub ground: [f32; 2],
    /// Its slope along and across the way they face.
    pub slope: Vec2,
    /// Where they look, as [`angles`] from straight ahead, and how much of it
    /// the head does, 0..1. The eyes do the rest.
    pub gaze: Vec2,
    pub eyes: Vec2,
    pub heed: f32,
}

impl Default for Build {
    fn default() -> Self {
        Self {
            wide: 1.0,
            head: 1.0,
            ground: [0.0; 2],
            slope: Vec2::ZERO,
            gaze: Vec2::ZERO,
            eyes: Vec2::ZERO,
            heed: 0.0,
        }
    }
}

/// Middle joint and end of a limb of two bones that reaches for `target` and
/// bends towards `pole`.
fn bend(root: Vec3, long: [f32; 2], target: Vec3, pole: Vec3) -> (Vec3, Vec3) {
    let way = target - root;
    let far = way.length();
    let [a, b] = long;
    let reach = far.max((a - b).abs() + 1e-3).min((a + b) * 0.999);
    let d = way / far.max(1e-6);
    let along = (a * a - b * b + reach * reach) / (2.0 * reach);
    let out = (a * a - along * along).max(0.0).sqrt();
    let p = (pole - d * pole.dot(d)).normalize_or(Vec3::Y);
    (root + d * along + p * out, root + d * reach)
}

fn arc(from: Vec3, to: Vec3) -> Quat {
    match (from.try_normalize(), to.try_normalize()) {
        (Some(a), Some(b)) => Quat::from_rotation_arc(a, b),
        _ => Quat::IDENTITY,
    }
}

/// Bones as the shader takes them: the rows of a matrix each.
pub type Bones = [[[f32; 4]; 3]; RIGID];

pub const AT_REST: Bones = [[
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
]; RIGID];

/// Where one point of the resting figure is now.
#[cfg(test)]
pub fn moved(bones: &Bones, bone: usize, at: Vec3) -> Vec3 {
    let p = at.extend(1.0);
    Vec3::from_array(bones[bone].map(|row| Vec4::from_array(row).dot(p)))
}

struct Solved {
    turn: [Quat; BONES],
    pelvis: Vec3,
}

/// Hips, trunk and arms of one stance.
fn trunk(joint: &[Vec3; BONES], tip: &[Vec3; 2], leg: f32, p: &Stance) -> Solved {
    let mut turn = [Quat::IDENTITY; BONES];
    let pelvis = joint[PELVIS] + Vec3::new(p.side, -p.drop, p.shift) * leg;
    turn[PELVIS] = p.hips;
    let step = Quat::IDENTITY.slerp(p.spine, 1.0 / 3.0);
    let (mut at, mut last) = (pelvis, PELVIS);
    for bone in SPINE {
        at += turn[last] * (joint[bone] - joint[last]);
        turn[bone] = turn[last] * step;
        last = bone;
    }
    let chest = turn[CHEST];
    let half = Quat::IDENTITY.slerp(p.head, 0.4);
    turn[NECK] = chest * half;
    turn[HEAD] = chest * p.head;
    for (s, [collar, up, low, hand]) in ARM.into_iter().enumerate() {
        turn[collar] = chest;
        let shoulder = at + chest * (joint[up] - joint[CHEST]);
        let (upper, fore) = (joint[low] - joint[up], joint[hand] - joint[low]);
        let long = [upper.length(), fore.length()];
        let target = match p.place[s] {
            Some(place) => place * leg,
            None => shoulder + chest * (p.hand[s] * (long[0] + long[1])),
        };
        let (elbow, wrist) = bend(shoulder, long, target, chest * p.elbow[s]);
        turn[up] = arc(upper, elbow - shoulder);
        turn[low] = arc(turn[up] * fore, wrist - elbow) * turn[up];
        let points = p.fingers[s].map_or(wrist - elbow, |d| chest * d);
        turn[hand] = arc(turn[low] * (tip[s] - joint[hand]), points) * turn[low];
    }
    Solved { turn, pelvis }
}

/// Every bone of a figure on its way from the stance `from` to `to`; `share` of
/// it is done.
pub fn solve(frame: &Frame, build: &Build, from: &Stance, to: &Stance, share: f32) -> Bones {
    let leg = frame.leg();
    let wide = Vec3::new(build.wide, 1.0, build.wide);
    let joint = frame.joint.map(|j| j * wide);
    let tip = frame.tip.map(|t| t * wide);
    let mut solved = trunk(&joint, &tip, leg, to);
    if share < 1.0 {
        let before = trunk(&joint, &tip, leg, from);
        for (now, was) in solved.turn.iter_mut().zip(before.turn) {
            *now = was.slerp(*now, share);
        }
        solved.pelvis = before.pelvis.lerp(solved.pelvis, share);
    }
    let Solved {
        mut turn,
        mut pelvis,
    } = solved;

    // Down with the lower foot, or its leg would not reach.
    pelvis.y += build.ground[0].min(build.ground[1]).min(0.0);
    let mut at = [Vec3::ZERO; BONES];
    at[PELVIS] = pelvis;
    let mut last = PELVIS;
    for bone in SPINE {
        at[bone] = at[last] + turn[last] * (joint[bone] - joint[last]);
        last = bone;
    }

    // What they look at draws head and eyes.
    let chest = angles(turn[CHEST] * Vec3::NEG_Z);
    let gaze = chest + (build.gaze - chest).clamp(-HEAD_REACH, HEAD_REACH);
    let level = yaw(gaze.x) * pitch(-gaze.y);
    turn[HEAD] = turn[HEAD].slerp(level, build.heed);
    turn[NECK] = turn[NECK].slerp(turn[CHEST].slerp(turn[HEAD], 0.5), build.heed);
    let ahead = angles(turn[HEAD] * Vec3::NEG_Z);
    let glance = (build.eyes - ahead).clamp(-EYE_REACH, EYE_REACH);
    for eye in EYES {
        turn[eye] = turn[HEAD] * yaw(glance.x) * pitch(-glance.y);
    }

    let hang = |at: &mut [Vec3; BONES], turn: &[Quat; BONES], bone: usize, on: usize| {
        at[bone] = at[on] + turn[on] * (joint[bone] - joint[on]);
    };
    hang(&mut at, &turn, NECK, CHEST);
    hang(&mut at, &turn, HEAD, NECK);
    for eye in EYES {
        // The head may have another size than the neck it sits on.
        at[eye] = at[HEAD] + turn[HEAD] * ((frame.joint[eye] - frame.joint[HEAD]) * build.head);
    }
    for [collar, up, low, hand] in ARM {
        hang(&mut at, &turn, collar, CHEST);
        hang(&mut at, &turn, up, collar);
        hang(&mut at, &turn, low, up);
        hang(&mut at, &turn, hand, low);
    }

    for (s, [thigh, calf, foot, ball]) in LEG.into_iter().enumerate() {
        at[thigh] = at[PELVIS] + turn[PELVIS] * (joint[thigh] - joint[PELVIS]);
        let want = from.foot[s].lerp(to.foot[s], share) * leg;
        let tilt = from.tilt[s] + (to.tilt[s] - from.tilt[s]) * share;
        let sole = Vec3::new(joint[foot].x, 0.0, joint[foot].z);
        // On its toes, or on its heel.
        let pivot = if tilt > 0.0 {
            joint[ball].with_y(0.0)
        } else {
            sole + Vec3::Z * 0.04
        };
        let near = (1.0 - want.y * 6.0).clamp(0.0, 1.0);
        let limit = Vec2::splat(SOLE_TURN);
        let slope = build.slope.clamp(-limit, limit) * near;
        let lies = Quat::from_rotation_x(slope.x) * Quat::from_rotation_z(slope.y);
        turn[foot] = lies * pitch(tilt);
        let up = Vec3::Y * build.ground[s];
        let ankle = want + up + lies * ((pivot - sole) + pitch(tilt) * (joint[foot] - pivot));
        let knee = from.knee[s].lerp(to.knee[s], share);
        let (upper, lower) = (joint[calf] - joint[thigh], joint[foot] - joint[calf]);
        let long = [upper.length(), lower.length()];
        let (bent, end) = bend(at[thigh], long, ankle, turn[PELVIS] * knee);
        turn[thigh] = arc(upper, bent - at[thigh]);
        turn[calf] = arc(turn[thigh] * lower, end - bent) * turn[thigh];
        (at[calf], at[foot]) = (bent, end);
        at[ball] = end + turn[foot] * (joint[ball] - joint[foot]);
        turn[ball] = if tilt > 0.0 { lies } else { turn[foot] };
    }

    let breath = from.breath + (to.breath - from.breath) * share;
    let mut out: Bones = AT_REST;
    for bone in 0..BONES {
        let size = match bone {
            HEAD => Vec3::splat(build.head),
            _ if EYES.contains(&bone) => Vec3::splat(build.head),
            CHEST => wide * Vec3::new(1.0 + 0.006 * breath, 1.0, 1.0 + 0.022 * breath),
            _ => wide,
        };
        out[bone] = rows(turn[bone], size, at[bone], frame.joint[bone]);
    }
    out[BONES] = held(to, &joint, &tip, &at, &turn, leg);
    out
}

/// `size` first, then `turn`, about the point `own`, which comes to be `at`.
fn rows(turn: Quat, size: Vec3, at: Vec3, own: Vec3) -> [[f32; 4]; 3] {
    let m = Mat3::from_quat(turn) * Mat3::from_diagonal(size);
    let t = at - m * own;
    from_fn(|i| m.row(i).extend(t[i]).to_array())
}

/// Where the thing in hand is.
fn held(
    p: &Stance,
    joint: &[Vec3; BONES],
    tip: &[Vec3; 2],
    at: &[Vec3; BONES],
    turn: &[Quat; BONES],
    leg: f32,
) -> [[f32; 4]; 3] {
    let fist: [Vec3; 2] = from_fn(|s| {
        let hand = ARM[s][3];
        at[hand] + turn[hand] * (tip[s] - joint[hand]) * FIST
    });
    // Things are made for legs of 86 cm.
    let size = Vec3::splat((leg / 0.86).max(0.6));
    let forward = turn[PELVIS] * Vec3::NEG_Z;
    let up = match p.hold {
        Hold::Both => fist[0] - fist[1],
        Hold::Right => {
            let hand = ARM[1][3];
            let fore = turn[hand] * (tip[1] - joint[hand]);
            fore.cross(turn[CHEST] * Vec3::NEG_X)
        }
        Hold::Staff => {
            let foot = Vec3::new(fist[1].x + 0.05, 0.0, fist[1].z - 0.06);
            return rows(arc(Vec3::Y, fist[1] - foot), size, foot, Vec3::ZERO);
        }
        Hold::Between => {
            let mid = (fist[0] + fist[1]) / 2.0;
            let across = (fist[1] - fist[0]).with_y(0.0);
            return rows(arc(Vec3::X, across), size, mid, Vec3::ZERO);
        }
        Hold::Nothing | Hold::Ground => {
            return rows(Quat::IDENTITY, size, Vec3::Z * p.shift * leg, Vec3::ZERO);
        }
    };
    let up = up.normalize_or(Vec3::Y);
    let ahead = forward + Vec3::NEG_Y * 1.2;
    let back = -(ahead - up * up.dot(ahead)).normalize_or(Vec3::NEG_Z);
    let m = Mat3::from_cols(up.cross(back), up, back);
    rows(Quat::from_mat3(&m), size, fist[1], Vec3::ZERO)
}
