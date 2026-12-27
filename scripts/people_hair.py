"""Hair for `people.py`: strips of strands that follow the scalp, as games do it, with a texture of
painted strands. Close up they are strips; farther off a closed shell of the same shape and colour.
"""
import math

import numpy as np

from people_body import *

# Columns of the strand page: dense, looser, wisps, curls. See `strand_page`.
COLUMNS = 4


def strand_page(size=1024, seed=4):
    """Colour is the light a strand catches (R), its own random tone (G) and its depth (B); alpha is cover."""
    from PIL import Image
    big = 2
    wide, tall = size * big, size * big
    rng = np.random.default_rng(seed)
    light, tone, depth, cover = (np.zeros((tall, wide), "f4") for _ in range(4))
    column = wide // COLUMNS
    rows = np.arange(tall)
    v = rows / tall
    for c in range(COLUMNS):
        many, spread, wave, thick = ((210, .47, .010, 2.6), (120, .46, .020, 2.4), (40, .42, .035, 2.0), (130, .45, .075, 2.4))[c]
        # Hair of a lock is of one tone, lock by lock.
        locks = rng.uniform(0, 1, 16)
        for i in range(many):
            z = i / many
            x0 = rng.uniform(-spread, spread)
            # Strands of a lock run together towards the tip.
            lock = round(x0 * 5) / 5
            close = rng.uniform(.25, .65)
            turns, phase = rng.uniform(.6, 1.6) * (4 if c == 3 else 1), rng.uniform(0, 6.3)
            if c == 3:
                phase = lock * 9 + rng.normal(0, .5)
            x = x0 * (1 - v ** 2 * close) + lock * v ** 2 * close * .8 + wave * np.sin(turns * 2 * math.pi * v + phase) * (.3 + v)
            end = 1 - abs(rng.normal(0, .24)) - .02
            # Under others the roots make a whole; those of wisps are seen, and no two begin in line.
            start = abs(rng.normal(0, (.03, .05, .12, .05)[c]))
            alive = (v < end) & (v > start)
            r = thick * big / 2 * np.clip((end - v) / .35, .2, 1) * np.clip((v - start) / .08, .35, 1) * rng.uniform(.7, 1.25)
            mid = (c + .5 + x * .98) * column
            own = np.clip(.75 * locks[int((x0 + .5) * 15)] + .45 * rng.uniform(0, 1) - .05, .05, 1)
            for d in range(-8, 9):
                px = np.round(mid).astype(int) + d
                ok = alive & (px >= c * column + 2) & (px < (c + 1) * column - 2)
                across = (px + .0 - mid) / np.maximum(r, .5)
                a = np.clip((1 - np.abs(across)) * np.maximum(r, .5) + .5, 0, 1)
                ok &= a > 0
                yy, xx, aa = rows[ok], px[ok], a[ok]
                shine = (.55 + .45 * np.sqrt(np.clip(1 - across[ok] ** 2, 0, 1))) * (.55 + .45 * z)
                for page, value in ((light, shine), (tone, own), (depth, z)):
                    page[yy, xx] = page[yy, xx] * (1 - aa) + value * aa
                cover[yy, xx] = np.maximum(cover[yy, xx], aa)
    pages = []
    for p in (light, tone, depth):
        # Colour goes on under the gaps, so that small mipmaps have no dark fringe.
        filled, w = p * cover, cover.copy()
        for r in (4, 16, 64):
            k = np.ones(r) / r
            blur = lambda a: np.apply_along_axis(np.convolve, 1, a, k, "same")
            f, m = blur(filled), blur(w)
            filled = np.where(w > .02, filled, np.where(m > .001, f / np.maximum(m, .001) * .999, filled))
            w = np.where(w > .02, w, (m > .001) * 1.0)
        pages.append(np.where(cover > .02, p, filled))
    a = np.stack([*pages, cover], -1).reshape(size, big, size, big, 4).mean((1, 3))
    return Image.fromarray(np.clip(a * 255, 0, 255).astype("uint8"), "RGBA")


class Barber:
    def __init__(self, body, scalp, beard, head_part):
        """`scalp` and `beard` say 0..1 where hair grows, per body vertex."""
        from mathutils.bvhtree import BVHTree
        self.b, self.k = body, body.k
        pick = body.groups["body"] & body.is_in("head", "neck_01", "spine_03", "clavicle")
        faces = [f for f in body.faces if all(pick[v] for v in f)]
        p = Part(body.at, faces, body.weights)
        p.src = np.arange(len(body.at))
        p = p.keep(faces)
        self.skin = p
        self.n = p.normals()
        self.scalp, self.beard = scalp[p.src], beard[p.src]
        self.tree = BVHTree.FromPolygons(p.at.tolist(), [list(map(int, f)) for f in p.faces])
        skull = body.at[body.groups["body"] & body.is_in("head") & (body.at[:, 2] > body.joint[B["eye_l"]][2])]
        self.mid = (skull.min(0) + skull.max(0)) / 2
        self.mid[2] = body.joint[B["eye_l"]][2] + .012 * self.k
        self.top = skull[:, 2].max()
        self.radius = (skull.max(0) - skull.min(0)) / 2
        ear = body.at[body.groups["ears"]] if "ears" in body.groups else skull
        self.ear = np.array([np.abs(ear[:, 0]).max(), ear[:, 1].mean(), ear[:, 2].mean()])
        self.hat_line = self.mid[2] + .052 * self.k
        self.edges = {}

    def inside(self, mask):
        """For any point how far inside of the growth `mask` it is, metres."""
        from scipy.spatial import cKDTree
        if id(mask) not in self.edges:
            bare = cKDTree(self.skin.at[mask < .30])
            self.edges[id(mask)] = mask, bare
        bare = self.edges[id(mask)][1]
        return lambda p: float(bare.query(p)[0])

    def roots(self, mask, apart, rng):
        """Points spread over where `mask` is high, at least `apart` from each other."""
        t = np.array([(f[0], f[i], f[i + 1]) for f in self.skin.faces for i in range(1, len(f) - 1)])
        m = mask[t].mean(1)
        a, b, c = (self.skin.at[t[:, i]] for i in range(3))
        area = np.linalg.norm(np.cross(b - a, c - a), axis=1) * (m > .3) * m
        many = int(area.sum() / 2 / apart ** 2 * 6)
        pick = rng.choice(len(t), many, p=area / area.sum())
        u, v = rng.random((2, many))
        flip = u + v > 1
        u[flip], v[flip] = 1 - u[flip], 1 - v[flip]
        at = a[pick] + (b - a)[pick] * u[:, None] + (c - a)[pick] * v[:, None]
        from scipy.spatial import cKDTree
        tree, out, taken = cKDTree(at), [], np.zeros(many, bool)
        for i in range(many):
            if not taken[i]:
                out.append(i)
                taken[tree.query_ball_point(at[i], apart)] = True
        return at[out]

    def above(self, p, lift, hug=None):
        """The point moved so that it is `lift` off the skin, and no farther than `hug`."""
        from mathutils import Vector
        hit, n, _, _ = self.tree.find_nearest(Vector(p))
        hit, n = np.array(hit), np.array(n)
        far = (p - hit) @ n
        if far < lift:
            p = p + n * (lift - far)
        elif hug is not None and far > hug:
            p = p - n * (far - hug)
        return p, n

    def cards(self, roots, flow, length, width, lift, column, piece, seed, steps=6, hug=None, sag=0.0, curl=0.0, tint=HAIR,
              hang=0.0, up=0.0, mask=None, root=.50):
        """One strip a root. `flow(p, n, t)` is the way it is combed, `length(p)` how long it grows,
        `lift(t)` how far off the skin it lies. Towards the edge of `mask` hair grows finer, shorter and
        closer to the skin."""
        rng = np.random.default_rng(seed)
        root_shade = root
        at, uv, faces, shade, sway = [], [], [], [], []
        for root in roots:
            p, n = self.above(root, 0.0)
            far = 1.0 if mask is None else min(self.inside(mask)(root) / (.024 * self.k), 1)
            long = length(root) * rng.uniform(.75, 1.2) * (.70 + .30 * far)
            if long <= .002:
                continue
            w = width * rng.uniform(.7, 1.25) * (.55 + .45 * far)
            c = column if np.isscalar(column) else column[rng.integers(len(column))]
            if c < 2 and rng.random() > far * 1.6 - .25:
                c = 2 if far < .45 else 1
            flip, stray, bend = rng.random() < .5, rng.normal(0, .16), rng.uniform(0, 6.3)
            base = len(at)
            raise_ = rng.uniform(.6, 1.4) * (.25 + .75 * far)
            tone = rng.uniform(.82, 1.0)
            for i in range(steps + 1):
                t = i / steps
                q, n = self.above(p, lift(t) * raise_, None if hug is None else hug(t))
                p = q
                d = flow(p, n, t)
                d = d + np.array([0, 0, -1.0]) * sag * t + n * up * (1 - t)
                side = np.cross(n, d)
                side /= max(np.linalg.norm(side), 1e-6)
                d = d / max(np.linalg.norm(d), 1e-6) + side * (stray + curl * math.sin(bend + t * 9))
                d /= np.linalg.norm(d)
                half = w / 2 * (1 - .35 * t)
                for x in (-1, 1):
                    at.append(p + side * half * x - n * .0012 * abs(x))
                    uv.append(((c + .5 + .47 * x * (-1 if flip else 1)) / COLUMNS, .02 + .95 * t))
                    shade.append((root_shade + (1 - root_shade) * min(t * 2.5, 1)) * tone)
                    sway.append(hang * t * t)
                p = p + d * long / steps
            faces += [(base + 2 * i, base + 2 * i + 2, base + 2 * i + 3, base + 2 * i + 1) for i in range(steps)]
        return self.part(at, faces, uv, shade, sway, piece, tint)

    def part(self, at, faces, uv, shade, sway, piece, tint=HAIR):
        at = np.array(at).reshape(-1, 3)
        from scipy.spatial import cKDTree
        d, i = cKDTree(self.skin.at).query(at)
        w = np.zeros((len(at), len(BONES)))
        # Hair lies on neck and shoulders where it reaches them, else it is the head's.
        head = np.clip((at[:, 2] - self.b.joint[B["neck_01"]][2] - .03 * self.k) / (.06 * self.k), 0, 1)
        w[:, B["head"]] = head
        w[:, B["neck_01"]] = (1 - head) * .6
        w[:, B["spine_03"]] = (1 - head) * .4
        out = Part(at, faces, w, np.array(uv), HAIR_CARD, tint, piece)
        out.shade, out.hang = np.clip(np.array(shade), 0, 1), np.array(sway, float)
        out.src = np.where(d < .035, self.skin.src[i], -1)
        # Lit as one round thing rather than as a pile of strips.
        ball = (at - self.mid) / self.radius
        ball /= np.linalg.norm(ball, axis=1, keepdims=True)
        n = self.n[i] * .5 + ball * .7
        out.normal = n / np.linalg.norm(n, axis=1, keepdims=True)
        return out

    # Ways to comb.
    def tangent(self, n, d):
        d = d - n * (n @ d)
        return d / max(np.linalg.norm(d), 1e-6)

    def towards(self, goal):
        return lambda p, n, t: self.tangent(n, goal - p)

    def down(self, part_x=0.0, back=.35):
        """Parted, and down to the sides."""
        def flow(p, n, t):
            side = 1 if p[0] > part_x else -1
            over = np.clip((p[2] - self.mid[2]) / (self.top - self.mid[2]), 0, 1)
            return self.tangent(n, np.array([side * (.25 + 1.1 * over), back * (1 if p[1] < self.mid[1] + .02 else .2), -1.0 + .5 * over]))
        return flow

    def forward(self):
        """Short hair from the crown outwards."""
        crown = self.mid + np.array([.010, .045, 0]) * self.k
        def flow(p, n, t):
            d = p - crown
            d[2] = -abs(d[2]) * .4 - .02
            return self.tangent(n, d + np.array([.02, -.03, 0]))
        return flow

    def tufts(self, name):
        """A head of hair by name, as parts for its crown and its rim."""
        k, m = self.k, self.mid
        rng = np.random.default_rng(sum(map(ord, name)))
        above = lambda p: p[:, 2] > self.hat_line
        def both(suffix, flow, length, width, lift, column, apart, **more):
            out = []
            roots = self.roots(self.scalp, apart * k, rng)
            more.setdefault("mask", self.scalp)
            for piece, some in ((f"crown_{suffix}", roots[above(roots)]), (f"rim_{suffix}", roots[~above(roots)])):
                out.append(self.cards(some, flow, length, width * k, lift, column, piece, len(piece), **more))
            # Fine short hair along the edge, so that it does not begin like a cap.
            inside = self.inside(self.scalp)
            soft = self.roots(self.scalp, .0042 * k, rng)
            soft = soft[np.array([inside(p) < .010 * k for p in soft])]
            for piece, some in ((f"crown_{suffix}", soft[above(soft)]), (f"rim_{suffix}", soft[~above(soft)])):
                if len(some):
                    out.append(self.cards(some, flow, lambda p: .026 * k, .0075 * k, lambda t: (.0004 + .0030 * t) * k, (1, 2, 2), piece, 11 + len(piece),
                                          steps=3, curl=more.get("curl", 0) * .6, root=.70))
            return out
        thick = lambda a, b: (lambda t: (a + (b - a) * math.sin(math.pi * min(t * .8 + .1, 1))) * k)
        nape = np.array([0, m[1] + self.radius[1] * .98, m[2] - .055 * k])
        style, _, suffix = name.partition(":")
        if style == "cropped":
            return both(suffix, self.forward(), lambda p: (.034 + .022 * (p[2] > self.hat_line)) * k, .011, thick(.002, .008), (0, 1, 1), .0066, sag=.25, up=.25, steps=4, root=.72)
        if style == "collar":
            # To the collar, behind the ears.
            return both(suffix, self.down(.018 * k), lambda p: (.085 + .9 * max(p[2] - m[2], 0)) * k, .019, thick(.003, .012), (0, 1, 1), .0092, sag=.5, hug=lambda t: .020 * k, hang=.04, steps=7)
        if style == "queue":
            parts = both(suffix, self.towards(nape), lambda p: np.linalg.norm(nape - p) * 1.10, .019, thick(.002, .008), (0, 1), .0092, hug=lambda t: .011 * k, steps=8)
            return parts + self.tail(nape + [0, .012 * k, -.004 * k], .15 * k, .011 * k, "tail_" + suffix, seed=3, braided=False)
        if style == "curls":
            return both(suffix, self.forward(), lambda p: .038 * k, .020, thick(.004, .017), 3, .0082, sag=.1, up=.7, curl=.5, steps=4)
        if style == "bald":
            low = self.scalp * (self.skin.at[:, 2] < m[2] + .038 * k)
            roots = self.roots(low, .010 * k, rng)
            return [self.cards(roots, self.down(0, .5), lambda p: .055 * k, .022 * k, thick(.002, .010), (1, 2), "rim_" + suffix, 5, sag=.4, steps=5, mask=low)]
        if style == "bob":
            return both(suffix, self.down(-.015 * k, .1), lambda p: (.095 + 1.0 * max(p[2] - m[2], 0)) * k, .020, thick(.003, .013), (0, 1), .0092, sag=.6, hug=lambda t: .024 * k, hang=.05, steps=7)
        if style in ("bun", "braid", "crown_braid"):
            knot = np.array([0, m[1] + self.radius[1] * 1.02, m[2] + (.020 if style != "braid" else -.050) * k])
            parts = both(suffix, self.towards(knot), lambda p: np.linalg.norm(knot - p) * 1.12, .019, thick(.002, .011), (0, 0, 1), .0092, hug=lambda t: .013 * k, steps=8)
            tail = "tail_" + suffix
            if style == "bun":
                return parts + self.bun(knot + [0, .016 * k, 0], .036 * k, tail)
            if style == "braid":
                return parts + self.tail(knot + [0, .012 * k, 0], .34 * k, .017 * k, tail, seed=2)
            return parts + self.wreath(tail)
        if style == "two_braids":
            out = []
            goals = [np.array([x * (self.radius[0] * 1.02), m[1] + .030 * k, m[2] - .075 * k]) for x in (-1, 1)]
            flow = lambda p, n, t: self.tangent(n, goals[int(p[0] > 0)] - p)
            out += both(suffix, flow, lambda p: np.linalg.norm(goals[int(p[0] > 0)] - p) * 1.1, .019, thick(.002, .010), (0, 0, 1), .0092, hug=lambda t: .012 * k, steps=8)
            for i, g in enumerate(goals):
                out += self.tail(g, .22 * k, .013 * k, "rim_" + suffix, seed=4 + i, ahead=-.25)
            return out
        raise SystemExit(f"no hair called {name}")

    def strand(self, path, radius, piece, sides=6, twist=0.0, hang=None, column=0):
        """A rope of hair along a path."""
        path = np.asarray(path)
        d = np.gradient(path, axis=0)
        d /= np.linalg.norm(d, axis=1, keepdims=True)
        at, uv, shade, normal, sway = [], [], [], [], []
        u = np.cross(d[0], [.3, .2, 1.0]); u /= np.linalg.norm(u)
        n = len(path)
        length = np.append(0, np.cumsum(np.linalg.norm(np.diff(path, axis=0), axis=1)))
        for i in range(n):
            u = u - d[i] * (u @ d[i]); u /= np.linalg.norm(u)
            v = np.cross(d[i], u)
            r = radius(i / (n - 1))
            for q in range(sides + 1):
                a = 2 * math.pi * q / sides
                out = u * math.cos(a) + v * math.sin(a)
                at.append(path[i] + out * r)
                normal.append(out)
                uv.append(((column + .1 + .8 * abs((q / sides * 2) % 2 - 1)) / COLUMNS, .10 + .35 * ((length[i] / (.16 * self.k)) % 1 if False else min(length[i] / (.40 * self.k), 1))))
                shade.append(.82)
                sway.append(0 if hang is None else hang[i])
        s = sides + 1
        faces = [(i * s + q, i * s + q + 1, (i + 1) * s + q + 1, (i + 1) * s + q) for i in range(n - 1) for q in range(sides)]
        part = self.part(at, faces, uv, shade, sway, piece)
        part.normal = np.array(normal)
        t = part.triangles()
        if (normals(part.at, t) * part.normal).sum() < 0:
            part.faces = [f[::-1] for f in part.faces]
        return part

    def tail(self, start, long, r, piece, seed=0, braided=True, ahead=0.0):
        """Hair gathered at `start` that hangs down the back: plaited or tied."""
        k, steps = self.k, 34
        path, p = [], np.array(start, float)
        d = np.array([0, .55 if ahead >= 0 else -.10, -1.0])
        for i in range(steps):
            p, n = self.above(p, r * 1.05 + .004 * k)
            path.append(p)
            d = d * .7 + np.array([0, .02 + ahead * .5, -1.0]) * .3
            p = p + d / np.linalg.norm(d) * long / steps
        path = np.array(path)
        hang = np.linspace(0, 1, steps) ** 1.5 * .30
        out = []
        taper = lambda t: (1 - .45 * t) * (1 if t < .93 else .75)
        if braided:
            turns = long / (.052 * k)
            side = np.array([1.0, 0, 0])
            for s in range(3):
                t = np.linspace(0, 1, steps)
                w = 2 * math.pi * (turns * t + s / 3)
                back = np.cross(np.gradient(path, axis=0), side)
                back /= np.linalg.norm(back, axis=1, keepdims=True)
                fine = path + side * (r * .62 * np.sin(w) * (1 - .4 * t))[:, None] + back * (r * .30 * np.sin(2 * w) * (1 - .4 * t))[:, None]
                out.append(self.strand(fine, lambda t: r * .60 * taper(t), piece, 6, hang=hang))
        else:
            out.append(self.strand(path, lambda t: r * (1 - .25 * t), piece, 8, hang=hang))
        # The ribbon that ties it, and the loose end.
        for at_, n in ((2 if not braided else steps - 3, 1),):
            c = path[at_]
            tie = self.strand([c + [0, 0, .008 * k], c, c - [0, 0, .008 * k]], lambda t: r * 1.02 * (1 if not braided else .72), piece, 8, hang=hang[[at_] * 3])
            tie.layer, tie.tint = WOOL, HAT
            tie.uv = tie.uv * .1
            out.append(tie)
        end = path[-1]
        fan = [end + np.array([math.cos(a), math.sin(a), 0]) * r * .3 for a in np.arange(5) * 1.26]
        d = np.array([0, 0, -1.0])
        tuft = self.cards(np.array(fan), lambda p, n, t: d, lambda p: .05 * k, .020 * k, lambda t: r * .6, (1, 2), piece, 9, steps=3)
        tuft.hang[:] = hang[-1]
        return out + [tuft]

    def bun(self, c, r, piece):
        """A braid wound into a flat coil at the back of the head."""
        t = np.linspace(0, 1, 60)
        path = []
        for q in t:
            a, far = q * 2 * math.pi * 2.6, r * (1 - .72 * q)
            path.append(c + np.array([far * math.cos(a), .012 * self.k * q - .004 * self.k, far * math.sin(a)]))
        path = np.array(path)
        rope = r * .34
        out = []
        for s in range(3):
            w = 2 * math.pi * (t * 13 + s / 3)
            d = path - c
            d /= np.linalg.norm(d, axis=1, keepdims=True)
            fine = path + d * (rope * .5 * np.sin(w))[:, None] + np.array([0, 1.0, 0]) * (rope * .4 * np.sin(2 * w))[:, None]
            out.append(self.strand(fine, lambda q: rope * .62, piece, 5))
        return out

    def wreath(self, piece):
        """Plaits laid about the head."""
        t = np.linspace(0, 1, 90)
        rx, ry = self.radius[0] * 1.02, self.radius[1] * 1.02
        path = []
        for q in t:
            a = 2 * math.pi * q
            p = self.mid + np.array([rx * math.sin(a), -ry * math.cos(a) * .92 + .012 * self.k, (.062 - .016 * math.cos(a) * -1) * self.k])
            p, _ = self.above(p, .013 * self.k, .013 * self.k)
            path.append(p)
        path = np.array(path)
        out, r = [], .0125 * self.k
        for s in range(3):
            w = 2 * math.pi * (t * 17 + s / 3)
            d = path - self.mid
            d /= np.linalg.norm(d, axis=1, keepdims=True)
            fine = path + np.array([0, 0, 1.0]) * (r * .6 * np.sin(w))[:, None] + d * (r * .35 * np.sin(2 * w))[:, None]
            out.append(self.strand(fine, lambda q: r * .62, piece, 5))
        return out

    def whiskers(self, kind):
        k = self.k
        rng = np.random.default_rng(len(kind))
        lips = self.b.at[self.b.lips]
        mouth = lips.mean(0)
        lip = self.beard.copy()
        over = (self.skin.at[:, 2] > mouth[2]) & (np.abs(self.skin.at[:, 0]) < .030 * k) & (self.skin.at[:, 1] < mouth[1] + .03 * k)
        long = {"beard_short": .020, "beard_long": .070, "moustache": .017}[kind]
        mask = lip * over if kind == "moustache" else lip
        roots = self.roots(mask, (.0046 if kind != "beard_long" else .0054) * k, rng)
        def flow(p, n, t):
            side = np.sign(p[0]) if abs(p[0]) > .002 else rng.choice([-1, 1])
            if p[2] > mouth[2] + .002 and abs(p[0]) < .032 * k:
                return self.tangent(n, np.array([side * 1.1, 0, -.75]))
            return self.tangent(n, np.array([side * .12 - p[0] * 3, -.35, -1.0]))
        def length(p):
            middle = np.exp(-((p[0] / (.045 * k)) ** 2)) * np.clip((mouth[2] + .01 - p[2]) / (.03 * k), 0, 1)
            if p[2] > mouth[2] and abs(p[0]) < .035 * k:
                return .018 * k
            return (.012 + (long - .012) * (.35 + .65 * middle)) * k
        return self.cards(roots, flow, length, .0085 * k, lambda t: (.0006 + .006 * t) * k, (1, 2, 2), kind, 3, steps=4,
                          sag=.8 if kind == "beard_long" else .2, up=.45, mask=lip, curl=.25, root=.78)

    def shell(self, parts, piece, off):
        """The same head of hair as one closed skin, for where strips are finer than a pixel."""
        mask = self.scalp
        faces = [f for f in self.skin.faces if min(mask[v] for v in f) > .35]
        crown = piece.startswith("crown")
        z = self.skin.at[:, 2]
        faces = [f for f in faces if (np.mean([z[v] for v in f]) > self.hat_line) == crown]
        if not faces:
            return None
        base = Part(self.skin.at, faces, self.skin.weights)
        base.src = self.skin.src.copy()
        base.normal = self.n
        part = base.keep(faces)
        part.at = part.at + part.normal * off * self.k
        part.dyed(HAIR_CARD, HAIR, piece)
        turn = np.arctan2(part.at[:, 0], part.at[:, 1])
        part.uv = np.stack([(.5 + .3 * np.sin(turn * 5)) / COLUMNS, .15 + .25 * np.clip((self.top - part.at[:, 2]) / .2, 0, 1)], 1)
        part.shade[:] = .85
        return part
