//! The ground between the ways: faces, how a new way cuts them, and how one is
//! parted by a lane.
//!
//! All ground is faces from the start, those far out as wide as whole parishes.
//! A face is cut only by a way that comes, or when somebody is about to build in
//! it, and what belongs to a quarter is never cut again. So a street is always
//! older than the houses at it, and a lane ends at ways older than itself: that is
//! why old towns have so few crossroads.

use std::f64::consts::TAU;
use std::sync::Arc;

use super::geo::{Line, Luck, P, lean, meet, nearest_on, number, off};

/// The border of the map, which is no way.
pub const BORDER: u32 = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Border,
    /// The edge of a river; a path at most, until there is a quay.
    Bank,
    /// A way to other places.
    Arm,
    /// Between fields. When the fields are built over it is a street.
    Lane,
    /// Laid with the houses at it.
    Street,
    Rail,
    /// Under a town wall. When that falls, the widest street of the town.
    Wall,
}

#[derive(Clone, Debug)]
pub struct Way {
    pub line: Arc<Vec<P>>,
    pub kind: Kind,
    /// From its middle to the nearest wall that may stand at it.
    pub half: f64,
    /// The older ways that its two ends lie on.
    pub ends: [u32; 2],
    /// The quarter that laid it, if one did.
    pub quarter: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Nobody,
    Water,
    Quarter(u8),
    /// Kept open for all by the village: grass, until something great stands there.
    Common,
    /// A mark stands on it: its place among the marks.
    Mark(u8),
}

#[derive(Clone, Debug)]
pub struct Face {
    /// Hangs on how it came to be and not on when.
    pub name: u64,
    /// Counter-clockwise; edge `i` runs from point `i` to the next.
    pub at: Vec<P>,
    /// The way under each edge.
    pub ways: Vec<u32>,
    pub owner: Owner,
    pub area: f64,
    pub low: P,
    pub high: P,
}

/// A point on the edge of a face: the edge, and the share of it.
type Spot = (usize, f64);

impl Face {
    pub fn new(name: u64, at: Vec<P>, ways: Vec<u32>, owner: Owner) -> Self {
        let n = at.len();
        let twice: f64 = (0..n).map(|i| at[i].cross(at[(i + 1) % n])).sum();
        let fold = |f: fn(f64, f64) -> f64, from: f64| {
            let x = at.iter().map(|p| p.x).fold(from, f);
            P {
                x,
                y: at.iter().map(|p| p.y).fold(from, f),
            }
        };
        let (low, high) = (fold(f64::min, f64::MAX), fold(f64::max, f64::MIN));
        Self {
            name,
            at,
            ways,
            owner,
            area: twice / 2.0,
            low,
            high,
        }
    }

    pub fn edges(&self) -> impl Iterator<Item = (P, P, u32)> + '_ {
        let n = self.at.len();
        (0..n).map(move |i| (self.at[i], self.at[(i + 1) % n], self.ways[i]))
    }

    pub fn middle(&self) -> P {
        let o = self.at[0];
        let (mut sum, mut twice) = (P::default(), 0.0);
        for (a, b, _) in self.edges() {
            let k = (a - o).cross(b - o);
            sum = sum + ((a - o) + (b - o)) * k;
            twice += k;
        }
        if twice.abs() < 1e-9 {
            o
        } else {
            o + sum * (1.0 / (3.0 * twice))
        }
    }

    pub fn holds(&self, at: P) -> bool {
        if at.x < self.low.x || at.x > self.high.x || at.y < self.low.y || at.y > self.high.y {
            return false;
        }
        let mut inside = false;
        for (a, b, _) in self.edges() {
            if (a.y > at.y) != (b.y > at.y) && at.x < a.x + (b.x - a.x) * (at.y - a.y) / (b.y - a.y)
            {
                inside = !inside;
            }
        }
        inside
    }

    /// Metres from a point to the nearest ground of it, by its box.
    pub fn away(&self, at: P) -> f64 {
        let x = (self.low.x - at.x).max(at.x - self.high.x).max(0.0);
        let y = (self.low.y - at.y).max(at.y - self.high.y).max(0.0);
        x.hypot(y)
    }

    pub(super) fn nearest_edge(&self, at: P) -> (Spot, f64) {
        let mut best = ((0, 0.0), f64::MAX);
        for (i, (a, b, _)) in self.edges().enumerate() {
            let t = nearest_on(at, a, b);
            let d = at.to(a.mix(b, t));
            if d < best.1 {
                best = ((i, t), d);
            }
        }
        best
    }

    /// The ground's own directions: along it, and its length and breadth. With
    /// `along` given, measured in that direction.
    pub fn frame(&self, along: Option<f64>) -> (P, P, P) {
        let spans = |u: P| {
            let v = u.left();
            let (mut lo, mut hi) = (
                P {
                    x: f64::MAX,
                    y: f64::MAX,
                },
                P {
                    x: f64::MIN,
                    y: f64::MIN,
                },
            );
            for a in &self.at {
                let (x, y) = (a.dot(u), a.dot(v));
                lo = P {
                    x: lo.x.min(x),
                    y: lo.y.min(y),
                };
                hi = P {
                    x: hi.x.max(x),
                    y: hi.y.max(y),
                };
            }
            (u, lo, hi)
        };
        if let Some(angle) = along {
            return spans(P::polar(angle, 1.0));
        }
        let mut best: Option<((P, P, P), f64)> = None;
        // Short edges are the wiggles of a way and say nothing.
        let step = (self.at.len() / 24).max(1);
        for i in (0..self.at.len()).step_by(step) {
            let u = (self.at[(i + step) % self.at.len()] - self.at[i]).unit();
            let (_, lo, hi) = spans(u);
            let size = (hi.x - lo.x) * (hi.y - lo.y);
            if best.as_ref().is_none_or(|b| size < b.1) {
                let (wide, deep) = (hi.x - lo.x, hi.y - lo.y);
                best = Some((
                    if wide >= deep {
                        spans(u)
                    } else {
                        spans(u.left())
                    },
                    size,
                ));
            }
        }
        best.map_or_else(|| spans(P { x: 1.0, y: 0.0 }), |b| b.0)
    }

    /// Corners and ways met going round from one spot to the other.
    fn round(&self, from: Spot, to: Spot) -> (Vec<P>, Vec<u32>) {
        let n = self.at.len();
        let point = |s: Spot| self.at[s.0].mix(self.at[(s.0 + 1) % n], s.1);
        let (mut at, mut ways) = (vec![point(from)], vec![self.ways[from.0]]);
        let mut i = from.0;
        if !(from.0 == to.0 && to.1 >= from.1) {
            loop {
                i = (i + 1) % n;
                at.push(self.at[i]);
                ways.push(self.ways[i]);
                if i == to.0 {
                    break;
                }
            }
        }
        at.push(point(to));
        (at, ways)
    }

    /// Parts the ground along `line`, whose ends lie on two spots of the edge.
    fn part(&self, from: Spot, to: Spot, line: &[P], way: u32) -> Option<[Self; 2]> {
        let half = |a: Spot, b: Spot, back: Vec<P>, side: u64| {
            let (mut at, mut ways) = self.round(a, b);
            let last = at.len() - 1;
            // The end of the round is the start of the way back.
            at.truncate(last);
            at.push(back[0]);
            ways.extend(std::iter::repeat_n(way, back.len() - 1));
            at.extend_from_slice(&back[1..back.len() - 1]);
            let (mut p2, mut w2): (Vec<P>, Vec<u32>) = (Vec::new(), Vec::new());
            for i in 0..at.len() {
                if at[i].to(at[(i + 1) % at.len()]) > 0.02 {
                    p2.push(at[i]);
                    w2.push(ways[i]);
                }
            }
            (p2.len() >= 3).then(|| Self::new(number(&[self.name, side]), p2, w2, self.owner))
        };
        let back: Vec<P> = line.iter().rev().copied().collect();
        // Round from the start to the end of the cut, then back along it.
        let one = half(from, to, back, 1)?;
        let two = half(to, from, line.to_vec(), 2)?;
        let least = 120.0;
        (one.area > least && two.area > least).then_some([one, two])
    }
}

/// All ground and all ways.
#[derive(Clone, Debug, Default)]
pub struct Ground {
    pub faces: Vec<Face>,
    pub ways: Vec<Way>,
}

/// How a lane parts a face.
#[derive(Clone, Copy, Debug)]
pub struct Cut {
    /// Length and breadth that the parts should have.
    pub size: P,
    /// How far from the even share it may lie.
    pub loose: f64,
    /// Whether it bends to meet both sides squarely, or was drawn with a line.
    pub bends: bool,
    pub kind: Kind,
    pub half: f64,
    /// The direction of the length, where one plan was made for all.
    pub along: Option<f64>,
}

impl Ground {
    /// A field of its own round the middle, up to these borders.
    pub fn new(low: P, high: P) -> Self {
        let at = vec![
            low,
            P {
                x: high.x,
                y: low.y,
            },
            high,
            P {
                x: low.x,
                y: high.y,
            },
        ];
        let border = Way {
            line: Arc::new(at.clone()),
            kind: Kind::Border,
            half: 0.0,
            ends: [BORDER; 2],
            quarter: None,
        };
        Self {
            faces: vec![Face::new(1, at, vec![BORDER; 4], Owner::Nobody)],
            ways: vec![border],
        }
    }

    pub fn add(&mut self, line: Vec<P>, kind: Kind, half: f64) -> u32 {
        self.ways.push(Way {
            line: Arc::new(line),
            kind,
            half,
            ends: [BORDER; 2],
            quarter: None,
        });
        self.ways.len() as u32 - 1
    }

    pub fn face_at(&self, at: P) -> Option<usize> {
        self.faces.iter().position(|f| f.holds(at))
    }

    /// Cuts all free ground that a way passes. Ground of a quarter, and water,
    /// it passes without a mark.
    pub fn cut(&mut self, way: u32) {
        let line = Line::new(self.ways[way as usize].line.to_vec());
        if line.len() < 1.0 {
            return;
        }
        let mut next = Vec::with_capacity(self.faces.len() + 8);
        for face in std::mem::take(&mut self.faces) {
            if face.owner == Owner::Nobody && touches(&face, &line) {
                cut_face(face, &line, 0.0, way, &mut next);
            } else {
                next.push(face);
            }
        }
        self.faces = next;
    }

    /// Parts one face by a line that passes through it, and says where its parts lie.
    pub fn slice(&mut self, face: usize, line: Vec<P>, kind: Kind, half: f64) -> Vec<usize> {
        let way = self.add(line, kind, half);
        let line = Line::new(self.ways[way as usize].line.to_vec());
        let whole = self.faces.swap_remove(face);
        let first = self.faces.len();
        cut_face(whole, &line, 0.0, way, &mut self.faces);
        (first..self.faces.len()).collect()
    }

    /// Parts a face once, if it is larger than it should be.
    pub fn halve(&mut self, face: &Face, how: &Cut, clear: &dyn Fn(P) -> f64) -> Option<[Face; 2]> {
        let mut luck = Luck::of(&[face.name, 77]);
        let limit = 1.0 + 0.45 * luck.range(1.0 - how.loose, 1.0 + how.loose);
        for attempt in 0..TRIES {
            let (u, lo, hi) = face.frame(how.along);
            let (long, broad) = (hi.x - lo.x, hi.y - lo.y);
            let (a, b) = (long / how.size.x, broad / how.size.y);
            // Whichever is the more too large is parted.
            if a.max(b) < limit || face.area < 0.45 * how.size.x * how.size.y {
                return None;
            }
            let across = (a >= b) != (attempt % 3 == 2);
            let (times, from, span) = if across {
                (a, lo.x, long)
            } else {
                (b, lo.y, broad)
            };
            let parts = times.round().max(2.0);
            let share = (parts / 2.0).floor() / parts;
            let share = (share + luck.sway(how.loose + 0.02 * f64::from(attempt))).clamp(0.2, 0.8);
            let (axis, run) = if across { (u, u.left()) } else { (u.left(), u) };
            let tilt = if how.bends {
                luck.sway(how.loose * 0.9)
            } else {
                0.0
            };
            let run = P::polar(run.angle() + tilt, 1.0);
            let through = face.middle();
            let origin = through + axis * (from + span * share - through.dot(axis));
            let Some((from, to)) = chord(face, origin, run) else {
                continue;
            };
            let point = |s: Spot| face.at[s.0].mix(face.at[(s.0 + 1) % face.at.len()], s.1);
            let (a, b) = (point(from), point(to));
            let straight = vec![a, b];
            let mut line = if how.bends {
                bend(face, from, to, &mut luck)
            } else {
                straight.clone()
            };
            if line.len() > 2 && !lies_in(face, &line) {
                line = straight;
            }
            if !is_clear(&line, how.half, clear) {
                // Feet go round a house, and the lane is where the feet went.
                line = round_houses(line, how.half, clear);
                if !is_clear(&line, how.half, clear) || !lies_in(face, &line) {
                    continue;
                }
            }
            let way = self.ways.len() as u32;
            let Some(mut two) = face.part(from, to, &line, way) else {
                continue;
            };
            let quarter = match face.owner {
                Owner::Quarter(q) => Some(q),
                _ => None,
            };
            let ends = [face.ways[from.0], face.ways[to.0]];
            self.ways.push(Way {
                line: Arc::new(line),
                kind: how.kind,
                half: how.half,
                ends,
                quarter,
            });
            for f in &mut two {
                f.owner = face.owner;
            }
            return Some(two);
        }
        None
    }
}

fn touches(face: &Face, line: &Line) -> bool {
    line.at.windows(2).any(|s| {
        s[0].x.min(s[1].x) <= face.high.x
            && s[0].x.max(s[1].x) >= face.low.x
            && s[0].y.min(s[1].y) <= face.high.y
            && s[0].y.max(s[1].y) >= face.low.y
    })
}

/// How often a lane is tried elsewhere when a house stands in its way.
const TRIES: u32 = 14;

/// How near an end must be to an edge to lie on it, metres.
const ON: f64 = 0.5;

/// Cuts `face` by all of `line` from `done` metres on.
fn cut_face(face: Face, line: &Line, done: f64, way: u32, out: &mut Vec<Face>) {
    let mut hits: Vec<(f64, Spot)> = Vec::new();
    for k in 0..line.at.len() - 1 {
        if line.far(k + 1) < done {
            continue;
        }
        let (a, b) = (line.at[k], line.at[k + 1]);
        if a.x.max(b.x) < face.low.x
            || a.x.min(b.x) > face.high.x
            || a.y.max(b.y) < face.low.y
            || a.y.min(b.y) > face.high.y
        {
            continue;
        }
        for (i, (c, d, _)) in face.edges().enumerate() {
            if let Some((t, u)) = meet(a, b, c, d) {
                let s = line.far(k) + t * a.to(b);
                if s >= done {
                    hits.push((s, (i, u)));
                }
            }
        }
    }
    // An end that lies on the edge counts once, however the numbers fall.
    for end in [done, line.len()] {
        let (spot, away) = face.nearest_edge(line.point(end));
        if away < ON {
            hits.retain(|h| (h.0 - end).abs() > 2.0 * ON);
            hits.push((end, spot));
        }
    }
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    for two in hits.windows(2) {
        let ((s0, from), (s1, to)) = (two[0], two[1]);
        if s1 - s0 < 2.0 || !face.holds(line.point((s0 + s1) / 2.0)) {
            continue;
        }
        let inner = line.part(s0, s1);
        if let Some(halves) = face.part(from, to, &inner, way) {
            for half in halves {
                cut_face(half, line, s1, way, out);
            }
            return;
        }
    }
    out.push(face);
}

/// The longest run over the face through a point near its middle.
fn chord(face: &Face, through: P, run: P) -> Option<(Spot, Spot)> {
    let mut hits: Vec<(f64, Spot)> = Vec::new();
    for (i, (a, b, _)) in face.edges().enumerate() {
        let (sa, sb) = (run.cross(a - through), run.cross(b - through));
        if (sa > 0.0) != (sb > 0.0) {
            let t = (sa / (sa - sb)).clamp(0.0, 1.0);
            hits.push(((a.mix(b, t) - through).dot(run), (i, t)));
        }
    }
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    hits.as_chunks::<2>()
        .0
        .iter()
        .max_by(|a, b| (a[1].0 - a[0].0).total_cmp(&(b[1].0 - b[0].0)))
        .map(|c| (c[0].1, c[1].1))
}

/// A lane that leaves one way squarely and comes to the other squarely, and is not
/// quite straight between.
fn bend(face: &Face, from: Spot, to: Spot, luck: &mut Luck) -> Vec<P> {
    let n = face.at.len();
    let edge = |s: Spot| (face.at[s.0], face.at[(s.0 + 1) % n]);
    let ((a0, a1), (b0, b1)) = (edge(from), edge(to));
    let (a, b) = (a0.mix(a1, from.1), b0.mix(b1, to.1));
    let (far, dir) = (a.to(b), (b - a).unit());
    // Inwards from a counter-clockwise edge is to the left.
    let square = |e: P, way: P| {
        let n = e.unit().left();
        let n = if n.dot(way) < 0.0 { -n } else { n };
        // Only so far from the straight line as feet would go.
        let off = lean(way.angle(), n.angle()).clamp(-0.5, 0.5);
        P::polar(way.angle() + off * 0.8, 1.0)
    };
    let (d0, d1) = (square(a1 - a0, dir), square(b1 - b0, dir));
    let (c0, c1) = (a + d0 * (far * 0.36), b - d1 * (far * 0.36));
    let steps = ((far / 14.0) as usize).clamp(2, 60);
    let wave = luck.range(90.0, 210.0);
    let phase = luck.range(0.0, TAU);
    let swing = luck.range(0.01, 0.028) * far.min(260.0);
    (0..=steps)
        .map(|k| {
            let t = k as f64 / steps as f64;
            let r = 1.0 - t;
            let on =
                a * (r * r * r) + c0 * (3.0 * r * r * t) + c1 * (3.0 * r * t * t) + b * (t * t * t);
            // Nothing at the ends.
            let calm = (4.0 * t * r).min(1.0);
            on + dir.left() * (swing * calm * (t * far / wave * TAU + phase).sin())
        })
        .collect()
}

fn is_clear(line: &[P], half: f64, clear: &dyn Fn(P) -> f64) -> bool {
    line.windows(2).all(|s| {
        let steps = (s[0].to(s[1]) / 5.0).ceil().max(1.0) as usize;
        (0..=steps).all(|k| clear(s[0].mix(s[1], k as f64 / steps as f64)) >= half)
    })
}

/// Pushes a lane off the houses in its way, and lets it ease again between them.
fn round_houses(line: Vec<P>, half: f64, clear: &dyn Fn(P) -> f64) -> Vec<P> {
    const FEEL_M: f64 = 0.5;
    let far = Line::new(line);
    let steps = (far.len() / 7.0).ceil().max(3.0) as usize;
    let mut line: Vec<P> = (0..=steps)
        .map(|k| far.point(far.len() * k as f64 / steps as f64))
        .collect();
    let (x, y) = (P { x: FEEL_M, y: 0.0 }, P { x: 0.0, y: FEEL_M });
    for _ in 0..40 {
        let mut next = line.clone();
        for i in 1..steps {
            let at = (line[i - 1] + line[i] * 2.0 + line[i + 1]) * 0.25;
            let short = half + 1.2 - clear(at);
            next[i] = at;
            if short > 0.0 {
                let away = P {
                    x: clear(at + x) - clear(at - x),
                    y: clear(at + y) - clear(at - y),
                };
                if away.len() > 1e-6 {
                    next[i] = at + away.unit() * (short * 0.8);
                }
            }
        }
        line = next;
    }
    line
}

/// Whether a line keeps inside and off the edges, but for its ends.
fn lies_in(face: &Face, line: &[P]) -> bool {
    let (a, b) = (line[0], line[line.len() - 1]);
    let far = a.to(b);
    let keep = (far * 0.12).min(9.0);
    line[1..line.len() - 1].iter().all(|q| {
        face.holds(*q)
            && face.edges().all(|(c, d, _)| {
                let away = off(*q, c, d);
                away > keep.min(0.6 * q.to(a)).min(0.6 * q.to(b))
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::city::geo::p;

    #[test]
    fn cuts_keep_all_ground_and_know_their_ways() {
        let mut g = Ground::new(p(-1_000.0, -1_000.0), p(1_000.0, 1_000.0));
        let way = g.add(
            vec![
                p(-1_100.0, 30.0),
                p(-200.0, -80.0),
                p(300.0, 60.0),
                p(1_100.0, 0.0),
            ],
            Kind::Arm,
            8.0,
        );
        g.cut(way);
        assert_eq!(g.faces.len(), 2);
        let from_first = g.add(
            vec![p(300.0, 60.0), p(320.0, 500.0), p(200.0, 1_100.0)],
            Kind::Arm,
            8.0,
        );
        g.cut(from_first);
        assert_eq!(g.faces.len(), 3);
        let how = Cut {
            size: p(90.0, 60.0),
            loose: 0.2,
            bends: true,
            kind: Kind::Street,
            half: 3.0,
            along: None,
        };
        let mut open = std::mem::take(&mut g.faces);
        let mut done = Vec::new();
        while let Some(f) = open.pop() {
            match g.halve(&f, &how, &|_| 99.0) {
                Some(two) => open.extend(two),
                None => done.push(f),
            }
        }
        let all: f64 = done.iter().map(|f| f.area).sum();
        assert!((all - 4.0e6).abs() < 4.0, "{all}");
        assert!(done.len() > 400, "{}", done.len());
        assert!(
            done.iter()
                .all(|f| f.area > 0.0 && f.at.len() == f.ways.len())
        );
    }
}
