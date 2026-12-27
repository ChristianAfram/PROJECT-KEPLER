"""Clothes one over the other, for `people.py`: what lies under another piece is drawn in while that
one is worn, and hidden where it is well inside of it. What is `always` worn is settled for good.
"""
import numpy as np

from people_body import *

# Lies between two layers of cloth, metres; more for coarse ones, whose faces cut corners.
AIR_M = .004
FAR_AIR_M = .020
# And for every layer that may lie in between.
STEP_M = .0015
# Beyond the edge of what covers it cloth is still drawn in, less and less, so far: sleeves and
# what is on the trunk.
EASE_M, EDGE_M = .05, .03
# The furthest a vertex can be moved, 255 in the file.
DEEP_M = .08
# So far from the edge of what covers it cloth is hidden: under clothes that follow the trunk, and
# under what hangs and swings.
INSIDE_M, SWINGS_M = .035, .11
# So far above the hem of a skirt that is always worn there are no legs in the hose under it.
HANGS_M = .20
HEADWEAR = ("cap", "hat", "second_hat")
OVER = ("vest", "coat", "apron", "neckcloth", "shawl", "cap", "hat")


ARMS = [B[b + s] for b in ("upperarm", "lowerarm", "hand") for s in ("_l", "_r")]


def along(points, line):
    """The nearest points to these on a line of straight pieces."""
    best, to = np.full(len(points), np.inf), np.zeros_like(points)
    for a, b in zip(line[:-1], line[1:]):
        t = np.clip((points - a) @ (b - a) / max((b - a) @ (b - a), 1e-9), 0, 1)
        q = a + t[:, None] * (b - a)
        d = np.linalg.norm(points - q, axis=1)
        to[d < best], best = q[d < best], np.minimum(d, best)
    return to


class Middle:
    """Where the middle of the body is, seen from a point on it: what is further out on the ray from
    there through the point lies over the point."""

    def __init__(self, body, ground):
        j = self.j = {n: body.joint[i] - [0, 0, ground] for n, i in B.items()}
        self.spine = np.array([j[n] for n in ("pelvis", "spine_01", "spine_02", "spine_03", "neck_01", "head")])
        self.skull = (j["head"] + body.crown - [0, 0, ground]) / 2
        self.chest = (j["upperarm_l"][2] + j["upperarm_r"][2]) / 2 - .10 * body.k
        # The shoulders have their middle along the collar bones.
        self.broad, self.k = .55 * abs(j["upperarm_l"][0]), body.k
        self.sides = [s for _, s in sorted((j["upperarm_" + s][0], s) for s in "lr")]

    def limbs(self, at, names, longer):
        to = np.zeros_like(at)
        for s, pick in zip(self.sides, (at[:, 0] < 0, at[:, 0] >= 0)):
            line = [self.j[f"{n}_{s}"] for n in names]
            end = line[-1] - line[-2]
            to[pick] = along(at[pick], [*line[:-1], line[-1] + end / np.linalg.norm(end) * longer])
        return to

    def of(self, at, arm, name, tier):
        z = at[:, 2]
        to = np.stack([np.zeros(len(at)), np.interp(z, self.spine[:, 2], self.spine[:, 1]), z], 1)
        # Shoulders are seen from the chest, the neck from its own middle.
        wide = np.clip((np.linalg.norm((at - to)[:, :2], axis=1) - .06) / .08, 0, 1)
        to[:, 2] += wide * (np.minimum(z, self.chest) - z)
        high = np.clip((z - self.chest) / (.12 * self.k) + 1, 0, 1)
        to[:, 0] = np.clip(at[:, 0], -self.broad, self.broad) * wide * high
        if tier == BREECHES:
            leg = z < self.j["thigh_l"][2] - .04
            to[leg] = self.limbs(at[leg], ("thigh", "calf", "foot"), .0)
        to[arm] = self.limbs(at[arm], ("upperarm", "lowerarm", "hand"), .06)
        # Under a hood the head is seen from its own middle, and the shoulders are not.
        to[z > self.j["head"][2]] = self.skull
        return to


class Cover:
    """The outside of some pieces, arms and trunk apart, without the hems that are turned in."""

    def __init__(self, parts, middle, name="always"):
        from mathutils.bvhtree import BVHTree
        at, faces = joined(parts)
        self.middle, self.name, self.tier = middle, name, parts[0].tier
        turned = np.concatenate([p.turned for p in parts]) > .5
        arm = np.concatenate([p.weights[:, ARMS].sum(1) for p in parts])
        faces = [list(map(int, f)) for f in faces if not all(turned[v] for v in f)]
        share = [np.mean([arm[v] for v in f]) for f in faces]
        self.sleeved = max(share) > .98
        # A collar does not stand out of what is laid round the neck.
        self.neck = at[:, 2].max() - .035 if name in ("shawl", "neckcloth") else np.inf
        lots = [f for f, a in zip(faces, share) if a < .8], [f for f, a in zip(faces, share) if a > .2]
        self.trees = [BVHTree.FromPolygons(at.tolist(), lot) if lot else None for lot in lots]

    def over(self, at, arm):
        """Which of these points it covers, given how far they are of the arms; which way is out of it
        there; and how far each stands out, metres, negative if it lies under it."""
        from mathutils import Vector
        arm = arm > .5
        way = at - self.middle.of(at, arm, self.name, self.tier)
        far = np.linalg.norm(way, axis=1)
        way /= np.maximum(far, 1e-6)[:, None]
        covered, high = np.zeros(len(at), bool), np.zeros(len(at))
        for i, (a, w, r, of_arm) in enumerate(zip(at, way, far, arm)):
            tree = self.trees[int(of_arm)]
            if tree is None:
                continue
            if r < .003:
                w, r = np.array([0, -1.0, 0]), 0.0
            d = tree.ray_cast(Vector(a - w * r), Vector(w), r + (.12 if of_arm else .60))[3]
            # What stands out farther than any cloth is moved only happens to be behind it, as a hat is.
            if d is not None and r - d < DEEP_M:
                covered[i], high[i] = True, r - d
        return covered, way, high


def high_of(cover, at, arm):
    """How far these points are from the middle of the body, metres."""
    return np.linalg.norm(at - cover.middle.of(at, arm > .5, cover.name, cover.tier), axis=1)


def under(p, cover, inside, coarse):
    """How to move each vertex of `p` to lie below `cover`, which it covers, and which faces nobody
    sees under it."""
    from scipy.spatial import cKDTree
    every, arm = np.array(list(edges_of(p.faces)), int), p.weights[:, ARMS].sum(1)
    air = coarse + STEP_M * max(cover.tier - p.tier - 1, 0)
    covered, way, high = cover.over(p.at, arm)
    # An arm beside a vest is not under it.
    ours = np.ones(len(arm)) if cover.sleeved else np.clip((.70 - arm) / .20, 0, 1)
    covered &= ours > 0
    neck = np.inf if p.piece in HEADWEAR else cover.neck
    covered |= (p.at[:, 2] > neck) & (arm < .5)
    move = -way * np.where(covered, np.clip(high + air, 0, DEEP_M * .98) * ours, 0)[:, None]
    if not covered.any():
        return move, covered, np.zeros(len(p.faces), bool)
    # In the armpit neither arm nor trunk sees all of it.
    pit = (arm > .02) & (arm < .98) & cover.sleeved
    for _ in range(2):
        covered |= pit & (average(covered[:, None].astype(float), every)[:, 0] > .7)
    # Coarse faces leave gaps, and need more of what is below.
    inside += 6 * (coarse - AIR_M)
    far = np.full(len(p.at), np.inf) if covered.all() else cKDTree(p.at[~covered]).query(p.at)[0]
    gone = np.array([all(far[v] > inside and ours[v] == 1 for v in f) for f in p.faces])
    # The middle of a large face may be bare where its corners are not.
    lot = [list(f) for f, g in zip(p.faces, gone) if g]
    if lot:
        share = np.array([arm[f].mean() for f in lot])
        middles = np.array([p.at[f].mean(0) for f in lot])
        gone[gone] = cover.over(middles, share)[0] | (middles[:, 2] > neck) | (share > .02) & (share < .98) & cover.sleeved
    # Between its corners a face can still stand out.
    seen = [list(f) for f, g in zip(p.faces, gone) if not g and all(covered[v] for v in f)]
    ends = np.array([(f[i], f[i - 1]) for f in seen for i in range(len(f))] + [(f[0], f[len(f) // 2]) for f in seen], int)
    for _ in range(3 if seen else 0):
        at = p.at + move
        spots, share = zip(*[((at[f].mean(0)), arm[f].mean()) for f in seen])
        spots, share = np.vstack([spots, at[ends].mean(1)]), np.concatenate([share, arm[ends].mean(1)])
        here, _, high = cover.over(spots, share)
        high = np.where(here, np.clip(high + air / 2, 0, None), 0)
        more = np.zeros(len(at))
        for f, h in zip(seen, high):
            more[f] = np.maximum(more[f], h)
        for side in ends.T:
            np.maximum.at(more, side, high[len(seen):])
        if more.max() < .0005:
            break
        move -= way * (more * ours)[:, None]
    long = np.linalg.norm(move, axis=1, keepdims=True)
    move *= np.minimum(1, DEEP_M * .98 / np.maximum(long, 1e-9))
    # A cuff gathers the sleeve above it, and an edge presses what bulges beside it, less and less.
    if (cover.name == "always" or p.piece == "neckcloth") and not covered.all():
        d, i = cKDTree(p.at[covered]).query(p.at[~covered], k=min(6, covered.sum()))
        d, i = d.reshape(len(d), -1), i.reshape(len(d), -1)
        sleeve = arm[~covered] > .5
        ease = np.clip(1 - d[:, 0] / np.where(sleeve, EASE_M, EDGE_M), 0, 1)
        ease = ease * ease * (3 - 2 * ease)
        most = np.linalg.norm(move[covered], axis=1)[i].mean(1)
        # Never past the middle of what it goes round.
        move[~covered] = -way[~covered] * np.minimum(most * ease, .45 * (high_of(cover, p.at[~covered], arm[~covered])))[:, None]
    return move, covered | (np.linalg.norm(move, axis=1) > .0005), gone


def buried(p, over, middle, air):
    """Which faces of `p` nobody sees under these pieces that are always worn, each beginning where
    another ends."""
    from scipy.spatial import cKDTree
    arm = p.weights[:, ARMS].sum(1)
    lots = [list(f) for f in p.faces]
    share, mids = np.array([arm[f].mean() for f in lots]), np.array([p.at[f].mean(0) for f in lots])
    hidden, within, leg = np.zeros(len(p.at), bool), np.zeros(len(lots), bool), False
    for tier in sorted({q.tier for q in over}):
        cover = Cover([q for q in over if q.tier == tier], middle)
        for at, a, out in ((p.at, arm, hidden), (mids, share, within)):
            here, _, high = cover.over(at, a)
            out |= here & (high < air / 2) & (cover.sleeved | (a < .5))
        if tier == SKIRT and p.tier < SKIRT and p.swings:
            # One may see in from below.
            hem = min(q.at[:, 2].min() for q in over if q.tier == tier)
            within &= mids[:, 2] > hem + HANGS_M
            leg = True
    inside = (HANGS_M if leg else INSIDE_M) + 6 * (air - AIR_M)
    if hidden.all():
        return within
    far = cKDTree(p.at[~hidden]).query(p.at)[0]
    return within & np.array([all(far[v] > inside for v in f) for f in lots])


def settle(parts, middle, air=AIR_M):
    """For one level: draw in for good what always lies under what is always worn, and note the rest."""
    cloth = [p for p in parts if p.layer < SKIN and p.tier is not None and p.piece in ("always", *OVER)]
    always = [p for p in cloth if p.piece == "always"]
    for tier in sorted({p.tier for p in always})[1:]:
        cover = Cover([p for p in always if p.tier == tier], middle)
        for p in always:
            if p.tier >= tier:
                continue
            move, _, _ = under(p, cover, INSIDE_M, air)
            if p.normal is None:
                p.normal = p.normals()
            p.at = p.at + move
    # What all of it together hides is not kept. The farthest level keeps all of its few faces.
    for p in always if air < FAR_AIR_M else []:
        gone = buried(p, [q for q in always if q.tier > p.tier], middle, air)
        if gone.any() and not gone.all():
            p.__dict__.update(p.keep([f for f, g in zip(p.faces, gone) if not g]).__dict__)
    for p in cloth:
        p.under[:], p.shift[:], p.hidden = 0, 0, np.zeros(len(p.faces), int)
    for bit, name in enumerate(OVER):
        over = [p for p in cloth if p.piece == name and p.tier in (*TIERS.values(), HOOD)]
        if not over:
            continue
        cover, pressed = Cover(over, middle, name), []
        # From the outermost in: what is always worn stays in its order when it is pressed together.
        for p in sorted(cloth, key=lambda p: -p.tier):
            if p.piece == name or p.tier >= over[0].tier:
                continue
            move, covered, gone = under(p, cover, SWINGS_M if p.swings else INSIDE_M, air)
            arm = p.weights[:, ARMS].sum(1)
            for q in pressed:
                if q.tier <= p.tier:
                    continue
                here, way, high = q.over(p.at + move, arm)
                deeper = np.where(here & (high < DEEP_M / 2), np.clip(high + air / 2 + STEP_M, 0, None), 0) * (covered | (high > -air / 2))
                move -= way * deeper[:, None]
                covered |= deeper > 0
            long = np.linalg.norm(move, axis=1, keepdims=True)
            move *= np.minimum(1, DEEP_M * .98 / np.maximum(long, 1e-9))
            if p.piece == "always" and covered.any():
                lower = p.like(p.at + move, p.faces)
                pressed.append(Cover([lower], middle))
            longer = (move ** 2).sum(1) > (p.shift ** 2).sum(1)
            p.shift[longer] = move[longer]
            p.under |= covered.astype(int) << bit
            p.hidden |= gone.astype(int) << bit
    return parts


BANDS, ROUND = 8, 12


def bare(parts, middle):
    """At which heights cloth that is always worn does not go all the way round trunk and legs."""
    grid = [(x / 12, y / 12) for x in range(13) for y in range(13 - x)]
    lot = []
    for p in parts:
        if p.piece == "always" and p.layer < SKIN:
            a, b, c = (p.at[p.triangles()[:, i]] for i in range(3))
            lot += [a * x + b * y + c * (1 - x - y) for x, y in grid]
    at, j, out = np.vstack(lot), middle.j, []
    hip = j["thigh_l"][2]
    low, top = j["foot_l"][2] + .1 * hip, j["neck_01"][2] - .1 * hip
    for band in range(BANDS):
        z0, z1 = (low + (top - low) * (band + e) / BANDS for e in (0, 1))
        near = at[(at[:, 2] >= z0) & (at[:, 2] < z1)]
        z = (z0 + z1) / 2
        for s in "lr":
            axis = np.array([j[n + s] for n in ("foot_", "calf_", "thigh_")] if z < hip - .03 else [j["pelvis"], j["neck_01"]])
            x, y = (np.interp(z, axis[:, 2], axis[:, i]) for i in (0, 1))
            turn = np.arctan2(near[:, 0] - x, near[:, 1] - y) / 2 / np.pi
            if len(set(((turn + .5) * ROUND).astype(int) % ROUND)) < ROUND:
                out.append(round(float(z), 2))
    return out


def apart(p):
    """The part with vertices of their own for faces that are hidden under different pieces, so that
    each lot can be folded away by itself; and by which pieces, a vertex."""
    if p.hidden is None or not p.hidden.any():
        return p, np.zeros(len(p.at), int)
    ids, pick, kind, faces = {}, [], [], []
    for f, h in zip(p.faces, p.hidden):
        for v in f:
            if (v, h) not in ids:
                ids[v, h] = len(pick)
                pick.append(v)
                kind.append(h)
        faces.append(tuple(ids[v, h] for v in f))
    whole, pick = p.normals(), np.array(pick)
    out = p.like(p.at[pick], faces, pick)
    out.normal, out.under, out.shift = whole[pick], p.under[pick], p.shift[pick]
    return out, np.array(kind, int)
