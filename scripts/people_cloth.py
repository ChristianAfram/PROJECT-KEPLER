"""Clothes for `people.py`: garments cut around the standing figure and hung on it by Blender's
cloth solver, so that folds lie where weight puts them. Every figure gets its trunk, arms and legs
covered by what is `always` worn; the rest can be put on or left off.
"""
import hashlib, math, os

import numpy as np

from people_body import *


# ---------------------------------------------------------------- the solver

def mesh_of(name, at, faces):
    import bpy
    me = bpy.data.meshes.new(name)
    me.from_pydata(np.asarray(at).tolist(), [], [list(map(int, f)) for f in faces])
    me.update()
    ob = bpy.data.objects.new(name, me)
    bpy.context.scene.collection.objects.link(ob)
    return ob


def drape(cache, at, faces, pins, under, rest=None, grow=0.0, frames=32, stiff=.05, mass=.25):
    """Let cloth fall on the surfaces `under`. `pins` is 0..1 a vertex; `rest` the shape it was cut
    to, or it is cut `grow` larger than it is laid on, which is what makes folds."""
    key = hashlib.sha256()
    for a in (at, np.concatenate([np.asarray(f) for f in faces]), pins, rest if rest is not None else np.zeros(1),
              *(u[0] for u in under), np.array([grow, frames, stiff, mass])):
        key.update(np.round(np.asarray(a, float), 5).tobytes())
    file = cache / f"{key.hexdigest()[:24]}.npy"
    if file.exists():
        return np.load(file)
    import bpy
    scene = bpy.context.scene
    lies_on = []
    for u_at, u_faces in under:
        ob = mesh_of("under", u_at, u_faces)
        if len(u_faces) > 6000:
            # What lies below need not be as fine as what falls on it.
            coarse = ob.modifiers.new("d", "DECIMATE")
            coarse.ratio = 6000 / len(u_faces)
        ob.modifiers.new("c", "COLLISION")
        ob.collision.thickness_outer = .004
        ob.collision.thickness_inner = .02
        ob.collision.cloth_friction = 18
        ob.collision.damping = .8
        lies_on.append(ob)
    ob = mesh_of("cloth", at, faces)
    if rest is not None:
        ob.shape_key_add(name="Basis")
        cut = ob.shape_key_add(name="cut")
        cut.data.foreach_set("co", np.asarray(rest, "f4").ravel())
        cut.value = 0
    group = ob.vertex_groups.new(name="pin")
    for v in np.nonzero(pins > .001)[0]:
        group.add([int(v)], float(pins[v]), "REPLACE")
    mod = ob.modifiers.new("cloth", "CLOTH")
    s, c = mod.settings, mod.collision_settings
    s.quality, s.mass, s.air_damping = 4, mass, 2.5
    s.tension_stiffness = s.compression_stiffness = 22
    s.shear_stiffness = 6
    s.bending_model, s.bending_stiffness = "ANGULAR", stiff
    s.tension_damping = s.compression_damping = 12
    s.shear_damping, s.bending_damping = 8, 1.0
    s.vertex_group_mass, s.pin_stiffness = "pin", 1.0
    if rest is not None:
        s.rest_shape_key = cut
    else:
        s.shrink_min = s.shrink_max = -grow
    c.collision_quality, c.distance_min, c.use_self_collision = 3, .004, False
    mod.point_cache.frame_start, mod.point_cache.frame_end = 1, frames
    scene.frame_start, scene.frame_end = 1, frames
    for f in range(1, frames + 1):
        scene.frame_set(f)
    done = ob.evaluated_get(bpy.context.evaluated_depsgraph_get())
    me = done.to_mesh()
    out = np.zeros(len(me.vertices) * 3, "f4")
    me.vertices.foreach_get("co", out)
    done.to_mesh_clear()
    scene.frame_set(1)
    for o in [ob, *lies_on]:
        bpy.data.objects.remove(o)
    out = out.reshape(-1, 3).astype(float)
    if not np.isfinite(out).all() or np.abs(out - at).max() > .8:
        raise SystemExit("the cloth flew away")
    cache.mkdir(parents=True, exist_ok=True)
    # Whole or not at all: other lands may be at the same garment.
    part = file.with_suffix(f".{os.getpid()}.npy")
    np.save(part, out)
    os.replace(part, file)
    return out


def surface_of(part):
    return part.at, part.faces


def clear(part, under, least, rounds=3):
    """Push cloth out to at least `least` above the points of what lies right under it."""
    from scipy.spatial import cKDTree
    tree = cKDTree(under)
    every = np.array(list(edges_of(part.faces)), int)
    for _ in range(rounds):
        n = part.normals()
        for _ in range(4):
            n = average(n, every)
        n /= np.maximum(np.linalg.norm(n, axis=1, keepdims=True), 1e-9)
        d, i = tree.query(part.at, k=8)
        way = under[i] - part.at[:, None]
        high = (way * n[:, None]).sum(2)
        aside = np.linalg.norm(way - high[:, :, None] * n[:, None], axis=2)
        lift = np.where(aside < .010, high + least, 0).max(1).clip(0, .03)[:, None]
        # Neighbours come along, so that it does not dent.
        for _ in range(3):
            lift = np.maximum(lift, average(lift, every))
        for _ in range(10):
            lift = lift * .5 + average(lift, every) * .5
        part.at = part.at + n * lift
    return part


# ---------------------------------------------------------------- the tailor

class Tailor:
    def __init__(self, body, cache):
        self.b, self.cache, self.k = body, cache, body.k
        self.j = {n: body.joint[i] for n, i in B.items()}
        self.x, self.y, self.z = body.at.T
        j = self.j
        self.hip, self.knee, self.ankle = (j[b][2] for b in ("thigh_l", "calf_l", "foot_l"))
        self.waist, self.neck = j["spine_02"][2] + .02 * self.k, j["neck_01"][2]
        self.trunk = body.is_in("pelvis", "spine_01", "spine_02", "spine_03", "clavicle")
        fore = np.zeros(len(body.at))
        for s in "lr":
            a, b = j["lowerarm_" + s], j["hand_" + s]
            side = np.sign(a[0]) == np.sign(self.x)
            fore = np.where(side, (body.at - a) @ (b - a) / ((b - a) @ (b - a)), fore)
        self.fore = fore
        skin = body.groups["body"]
        # What cloth falls on; arms and hands would only be in the way of what hangs from the waist.
        self.figure = self.solid(skin)
        self.legs = self.solid(skin & body.is_in("pelvis", "spine_01", "spine_02", "spine_03", "thigh", "calf", "foot", "ball"))
        self.parts = []

    def solid(self, pick):
        faces = [f for f in self.b.faces if all(pick[v] for v in f)]
        p = Part(self.b.at, faces, self.b.weights).keep(faces)
        return p.at, p.faces

    def add(self, part, piece="always", tier=None):
        part.piece = piece
        if part.tier is None or piece != "always":
            part.tier = TIERS.get(piece, HAT_TIER) if tier is None else tier
        self.parts.append(part)
        return part

    def arms(self, end):
        return self.b.is_in("upperarm") | (self.b.is_in("lowerarm") & (self.fore < end))

    # Garments that follow trunk and arms.
    def upper(self, low, sleeve, off, wide, grow, stiff, layer, tint, under=(), seed=1, mass=.25, high=.012, times=2, open_front=None, cut_out=None):
        """A shirt, tunic top or coat down to `low`: full in body and sleeve by `wide`, closing at the
        rims. Without sleeves if `sleeve` is None; `cut_out` says what of the trunk it leaves free.
        Returns it hung, with uv of the cloth it was cut from."""
        b, k, z = self.b, self.k, self.z
        pick = self.trunk & (z > low) & (z < self.neck + high * k)
        if sleeve is not None:
            pick |= self.arms(sleeve) & (z < self.neck + high * k)
        if cut_out is not None:
            pick &= ~cut_out
        part = even_rim(b.surface("helper-tights", pick, times))
        rim = np.unique(rim_of(part))
        near = np.sqrt(np.min(((part.at[:, None] - part.at[rim][None, ::4]) ** 2).sum(2), 1))
        full = np.clip(near / (.10 * k), 0, 1) ** .6
        lumps = smooth_noise(part.at, .055 * k, seed)
        n = part.normals()
        part.at = part.at + n * (off * k + wide * k * full * (1 + .35 * lumps))[:, None]
        cut = part.at.copy()
        pins = np.zeros(len(part.at))
        pins[rim] = 1
        part.at = drape(self.cache, part.at, part.faces, pins, [self.figure, *map(surface_of, under)], grow=grow, stiff=stiff, mass=mass)
        part.wear = self.worn(part.at)
        part.dyed(layer, tint)
        soften(part, 1)
        if open_front:
            c = part.at
            stay = [f for f in part.faces if not all(c[v][1] < 0 and abs(c[v][0]) < open_front(c[v][2]) for v in f)]
            pos = part.at
            part = part.like(pos, stay)
            used = np.unique([v for f in stay for v in f])
            part, cut = part.keep(stay), cut[used]
            even_rim(part, 6)
        return wrap_uv(hem(part), shape=np.vstack([cut, cut[self._rim(part)]])) if len(self._rim(part)) else wrap_uv(part, shape=cut)

    @staticmethod
    def _rim(part):
        # As `hem` adds them.
        return np.array(sorted({v for e in edges_of(part.faces).values() if len(e) == 1 for v in e[0]}), int)

    def worn(self, at):
        """Where cloth rubs through first: elbows, knees, seat and cuffs."""
        out = np.zeros(len(at))
        for name, r in (("lowerarm_l", .055), ("lowerarm_r", .055), ("calf_l", .075), ("calf_r", .075), ("hand_l", .035), ("hand_r", .035)):
            out = np.maximum(out, np.exp(-((at - self.j[name]) ** 2).sum(1) / (2 * (r * self.k) ** 2)))
        return np.clip(out, 0, 1)

    def below(self, at, top):
        """Weights of cloth that hangs from the waist: with the hips above, with the legs below."""
        w = np.zeros((len(at), len(BONES)))
        low = np.clip((top - .04 * self.k - at[:, 2]) / (.30 * self.k), 0, 1)
        leg = low ** .8 * .94
        left = np.clip(.5 + at[:, 0] / (.26 * self.k) * np.sign(self.j["thigh_l"][0]), 0, 1)
        left = left * left * (3 - 2 * left)
        calf = np.clip((self.knee + .10 * self.k - at[:, 2]) / (.45 * self.k), 0, 1) * .62
        for s, share in (("l", left), ("r", 1 - left)):
            w[:, B["thigh_" + s]] = leg * share * (1 - calf)
            w[:, B["calf_" + s]] = leg * share * calf
        w[:, B["pelvis"]] = 1 - leg
        return w

    def skirt(self, top, low, full, layer, tint, under=(), seed=1, folds=26, stiff=.5, mass=.35, rows=None, cols=None,
              gap=0.0, half=None, off=.008, flare=.35, frames=38, wave=.007):
        """Cloth gathered into a band at `top` and hanging to `low`; `full` times as wide as the waist.
        `gap` leaves it open in front by that half angle; `half` keeps only that half angle: an apron."""
        k = self.k
        rows = rows or max(int((top - low) / (.0165 * k)), 8)
        cols = cols or 150
        arms = [B[b + s] for b in ("upperarm", "lowerarm", "hand") for s in ("_l", "_r")]
        around = np.vstack([self.legs[0], *(p.at[p.weights[:, arms].sum(1) < .2] for p in under)])
        ring = around[np.abs(around[:, 2] - top) < .018 * k]
        ring = ring[np.abs(ring[:, 0]) < .24 * k]
        c = np.array([0, (ring[:, 1].min() + ring[:, 1].max()) / 2])
        rx, ry = np.abs(ring[:, 0]).max() + off * k, (ring[:, 1].max() - ring[:, 1].min()) / 2 + off * k
        whole = gap == 0 and half is None
        a = np.linspace(0, 2 * math.pi, cols, endpoint=False) if whole else \
            np.linspace(gap, 2 * math.pi - gap, cols) if half is None else np.linspace(-half, half, cols)
        # How wide everything below is, so that the cloth starts outside of it.
        seen = around[around[:, 2] < top + .01]
        out, cut = [], []
        reach = np.ones(cols)
        for i in range(rows):
            t = i / (rows - 1)
            z = top + (low - top) * t
            near = seen[np.abs(seen[:, 2] - z) < .02 * k][:, :2] - c
            if len(near):
                angle, r = np.arctan2(near[:, 0], -near[:, 1]), np.hypot(near[:, 0] / rx, near[:, 1] / ry)
                for q in range(cols):
                    d = np.abs((angle - a[q] + math.pi) % (2 * math.pi) - math.pi)
                    hit = r[d < .22]
                    if len(hit):
                        reach[q] = max(reach[q], hit.max() + .03)
            if i:
                for _ in range(4):
                    reach = np.maximum(reach, (np.roll(reach, 1) + np.roll(reach, -1)) / 2) if whole else reach
            ripple = np.sin(a * folds + .8 * np.sin(a * 5 + seed)) * (wave + .012 * t) * k
            wide = np.maximum(reach, 1 + t * .3)
            out.append(np.stack([c[0] + np.sin(a) * (rx * wide + ripple), c[1] - np.cos(a) * (ry * wide + ripple), np.full(cols, z)], 1))
            r = (rx + ry) / 2 * full * (1 + flare * t)
            cut.append(np.stack([c[0] + np.sin(a) * r, c[1] - np.cos(a) * r, np.full(cols, z)], 1))
        at, cut = np.vstack(out), np.vstack(cut)
        ends = cols if whole else cols - 1
        faces = [(i * cols + q, i * cols + (q + 1) % cols, (i + 1) * cols + (q + 1) % cols, (i + 1) * cols + q)
                 for i in range(rows - 1) for q in range(ends)]
        faces = [f[::-1] for f in faces]
        pins = np.zeros(len(at))
        pins[:cols] = 1
        pins[cols:2 * cols] = .5
        at = drape(self.cache, at, faces, pins, [self.legs, *map(surface_of, under)], rest=cut, stiff=stiff, mass=mass, frames=frames)
        part = Part(at, faces, self.below(at, top), None, layer, tint)
        part.tier, part.swings = SKIRT, True
        t = np.repeat(np.linspace(0, 1, rows), cols)
        part.hang = t ** 1.6
        turn = np.tile(a, rows)
        size = FABRIC_M[layer]
        part.uv = np.stack([turn * (rx + ry) / 2 * full, t * (top - low)], 1) / size
        if whole:
            # The seam: the last column of faces gets a first column of its own.
            dup = lambda i, q: i * cols + q if q < cols else rows * cols + i
            faces = [(i * cols + q, dup(i, q + 1), dup(i + 1, q + 1), (i + 1) * cols + q)[::-1] for i in range(rows - 1) for q in range(cols)]
            part = part.like(np.vstack([part.at, part.at[::cols]]), faces, np.append(np.arange(rows * cols), np.arange(rows) * cols))
            part.uv[rows * cols:, 0] += 2 * math.pi * (rx + ry) / 2 * full / size
        return hem(part)

    def breeches(self, layer, tint, low=None, wide=.016, grow=.08, seed=1):
        k, low = self.k, self.knee - .07 * self.k if low is None else low
        pick = (self.b.is_in("thigh", "calf") & (self.z > low)) | (self.b.is_in("pelvis", "spine_01", "spine_02") & (self.z < self.waist + .02 * k))
        part = even_rim(self.b.surface("helper-tights", pick, 2))
        rim = np.unique(rim_of(part))
        near = np.sqrt(np.min(((part.at[:, None] - part.at[rim][None, ::4]) ** 2).sum(2), 1))
        full = np.clip(near / (.09 * k), 0, 1) ** .6
        part.at = part.at + part.normals() * (.007 * k + wide * k * full * (1 + .35 * smooth_noise(part.at, .06 * k, seed)))[:, None]
        cut = part.at.copy()
        pins = np.zeros(len(part.at))
        pins[rim] = 1
        part.at = drape(self.cache, part.at, part.faces, pins, [self.legs], grow=grow, stiff=.12, mass=.3, frames=28)
        part.wear = self.worn(part.at)
        soften(part, 1)
        part.dyed(layer, tint)
        part.tier, part.swings = BREECHES, True
        return wrap_uv(hem(part), shape=np.vstack([cut, cut[self._rim(part)]]))

    def hose(self, layer, tint, wound=False, loose=.0012, high=.02):
        out = []
        for s in "lr":
            near = np.sign(self.x) == np.sign(self.j["thigh_" + s][0])
            p = even_rim(self.b.surface("helper-tights", near & self.b.is_in("calf", "foot") & (self.z > self.ankle - .03 * self.k) & (self.z < self.knee + high * self.k), 2))
            creases = smooth_noise(p.at * [1, 1, 2.6], .05, 7)
            p.at = p.at + p.normals() * (.005 + loose * creases * (1 + 2 * (p.at[:, 2] < self.ankle + .06 * self.k)))[:, None]
            if wound:
                # Bands wound round the shin.
                turn = np.arctan2(p.at[:, 0] - self.j["calf_" + s][0], p.at[:, 1] - self.j["calf_" + s][1])
                wave = np.mod(p.at[:, 2] / (.030 * self.k) + turn / (2 * math.pi), 1)
                p.at = p.at + p.normals() * (.0035 * wave)[:, None]
                p.shade = np.clip(.55 + .55 * wave, 0, 1)
            p.wear = self.worn(p.at)
            p.tier, p.swings = HOSE, True
            out.append(wrap_uv(hem(p.dyed(layer, tint), .004), self.j["calf_" + s][0]))
        return out

    def band(self, z, tall, off, layer, tint, under, sides=64, loose=.0015, rows=5, slant=0.0, seed=1, lap=None):
        """Cloth or leather round the waist over everything `under`."""
        k = self.k
        at = np.vstack([p.at for p in under])
        w = np.vstack([p.weights for p in under])
        arm = [B[b + s] for b in ("upperarm", "lowerarm", "hand") for s in ("_l", "_r")]
        at = at[w[:, arm].sum(1) < .2]
        heights = np.linspace(z + tall * k / 2, z - tall * k / 2, rows)
        near = at[np.abs(at[:, 2] - z) < tall * k / 2 + .01]
        c = np.array([0, (near[:, 1].min() + near[:, 1].max()) / 2])
        a = np.arange(sides) * 2 * math.pi / sides
        angle, r = np.arctan2(near[:, 0], -(near[:, 1] - c[1])), np.hypot(near[:, 0], near[:, 1] - c[1])
        far = np.array([np.percentile(r[np.abs((angle - q + math.pi) % (2 * math.pi) - math.pi) < .12], 88) for q in a])
        for _ in range(3):
            far = np.maximum(far * .5 + (np.roll(far, 1) + np.roll(far, -1)) / 4, far * .97)
        points = []
        rng = np.random.default_rng(seed)
        phase = rng.uniform(0, 6.3, 4)
        for i, h in enumerate(heights):
            t = i / (rows - 1)
            fold = np.sin(t * math.pi) ** .5
            r = far + off * k * (.35 + .65 * fold) + loose * k * np.sin(3 * a + phase[0] + 5 * t) + loose * k * np.sin(9 * a + phase[1] + 9 * t)
            points.append(np.stack([np.sin(a) * r, c[1] - np.cos(a) * r, h + slant * k * np.sin(a + phase[2])], 1))
        points = np.vstack(points)
        faces = [(i * sides + q, (i + 1) * sides + q, (i + 1) * sides + (q + 1) % sides, i * sides + (q + 1) % sides)
                 for i in range(rows - 1) for q in range(sides)]
        w = np.zeros((len(points), len(BONES)))
        w[:, B["spine_01"]], w[:, B["pelvis"]] = .5, .5
        part = Part(points, faces, w, None, layer, tint)
        part.tier = BELT
        t = np.repeat(np.linspace(0, 1, rows), sides)
        part.shade = .55 + .45 * np.sin(t * math.pi) ** .6
        if loose > .002:
            part.shade = part.shade * (.8 + .2 * np.sin(t * 16 + 1.5 * np.tile(np.sin(a * 2 + phase[3]), rows)))
        return wrap_uv(part)

    def cuffs(self, layer, tint, off, piece="always", tall=.048, at=.945):
        """Bands that gather the sleeves."""
        for s in "lr":
            a, b = self.j["lowerarm_" + s], self.j["hand_" + s]
            d = (b - a) / np.linalg.norm(b - a)
            u = np.cross(d, [0, 1.0, 0]); u /= np.linalg.norm(u)
            v = np.cross(d, u)
            near = self.b.groups["body"] & self.b.is_in("lowerarm", "hand") & (np.sign(self.x) == np.sign(a[0]))
            c = a + (b - a) * at
            p = self.b.at[near] - c
            ring = p[np.abs(p @ d) < .02 * self.k]
            ru, rv = np.abs(ring @ u).max() + off * self.k, np.abs(ring @ v).max() + off * self.k
            pts, n = [], 18
            for h, r in ((-.5, .96), (-.4, 1.06), (.4, 1.06), (.5, .94)):
                for q in range(n):
                    t = 2 * math.pi * q / n
                    pts.append(c + d * h * tall * self.k + u * ru * r * math.cos(t) + v * rv * r * math.sin(t))
            faces = [(i * n + q, i * n + (q + 1) % n, (i + 1) * n + (q + 1) % n, (i + 1) * n + q) for i in range(3) for q in range(n)]
            w = np.zeros((len(pts), len(BONES)))
            w[:, B["lowerarm_" + s]], w[:, B["hand_" + s]] = .75, .25
            part = Part(np.array(pts), faces, w, None, layer, tint)
            out = part.at - c
            if (part.normals() * (out - np.outer(out @ d, d))).sum() < 0:
                part.faces = [f[::-1] for f in part.faces]
            part.wear[:] = .8
            part.tier = SHELL
            part.shade = np.repeat([.6, 1, 1, .6], n)
            self.add(wrap_uv(part, c[0]), piece)

    def buttons(self, part, low, high, every, layer, tint, piece, side=.012):
        """A row of buttons down the front of a garment."""
        k = self.k
        front = np.abs(part.at[:, 0] - side * k) < .02 * k
        for z in np.arange(high, low, -every * k):
            near = np.nonzero(front & (np.abs(part.at[:, 2] - z) < .015 * k) & (part.at[:, 1] < 0))[0]
            if not len(near):
                continue
            i = near[np.argmin(part.at[near, 1])]
            c = np.array([side * k, part.at[i, 1] - .002, z])
            ring = [c + [.008 * k * math.cos(a), 0, .008 * k * math.sin(a)] for a in np.arange(8) * math.pi / 4]
            top = [c + [.005 * k * math.cos(a), -.004 * k, .005 * k * math.sin(a)] for a in np.arange(8) * math.pi / 4]
            faces = [(q, (q + 1) % 8, 8 + (q + 1) % 8, 8 + q) for q in range(8)] + [tuple(range(8, 16))]
            self.add(Part(np.array(ring + top), faces, np.repeat(part.weights[i:i + 1], 16, 0), None, layer, tint), piece, part.tier)

    # About the neck and shoulders.
    def neckcloth(self, layer, tint, over, piece, low=.055, high=.045, off=.012, tails=True, seed=5, rounds=5):
        """A square of cloth folded about the neck and knotted in front."""
        from mathutils import Vector
        from mathutils.bvhtree import BVHTree
        k, sides, rows = self.k, 56, 15
        b = self.b
        chest = b.groups["body"] & b.is_in("neck", "spine_02", "spine_03", "clavicle", "upperarm")
        tree = BVHTree.FromPolygons(*joined_lists([over, Part(b.at, [f for f in b.faces if all(chest[v] for v in f)], b.weights)]))
        c = self.j["neck_01"] + [0, 0, .004 * k]
        a = np.arange(sides) * 2 * math.pi / sides
        front = np.clip(np.cos(a), 0, 1) ** 2
        # Rows run like the lines of latitude of a ball about the root of the neck.
        top, bottom = math.atan2(high, .062), -np.radians(9 + 270 * low + 13 * front)
        lean = np.array([top + (bottom - top) * t for t in np.linspace(0, 1, rows)])
        way = np.stack([np.cos(lean) * np.sin(a), -np.cos(lean) * np.cos(a), np.sin(lean)], 2)
        far = np.full((rows, sides), np.nan)
        for r in range(rows):
            for q in range(sides):
                hit = tree.ray_cast(Vector(c + way[r, q] * .30), Vector(-way[r, q]), .30)
                if hit[0] is not None:
                    far[r, q] = .30 - hit[3]
        # Where there is nothing, only chin or arm, as wide as beside it.
        while np.isnan(far).any():
            beside = np.stack([np.roll(far, 1, 1), np.roll(far, -1, 1), np.vstack([far[1:], far[-1:]]), np.vstack([far[:1], far[:-1]])])
            known = np.isfinite(beside)
            mean = np.where(known, beside, 0).sum(0) / np.maximum(known.sum(0), 1)
            far = np.where(np.isfinite(far), far, np.where(known.any(0), mean, np.nan))
        for _ in range(rounds):
            beside = (np.roll(far, 1, 1) + np.roll(far, -1, 1)) / 2
            far = np.maximum(far, beside) * .7 + beside * .3
            far = far * .8 + (np.vstack([far[:1], far[:-1]]) + np.vstack([far[1:], far[-1:]])) * .1
        t = np.linspace(0, 1, rows)[:, None]
        fold = np.sin(t * 17 + 1.3 * np.cos(a) + .7 * np.sin(2 * a + seed) + seed)
        far += (off * (.75 + .5 * np.sin(math.pi * np.clip(t * 1.15, 0, 1)) ** .5) + .0050 * fold * np.clip(t * 4, 0, 1)) * k
        at = (c + way * far[:, :, None]).reshape(-1, 3)
        faces = [(r * sides + q, r * sides + (q + 1) % sides, (r + 1) * sides + (q + 1) % sides, (r + 1) * sides + q) for r in range(rows - 1) for q in range(sides)]
        from scipy.spatial import cKDTree
        near = cKDTree(self.b.at[self.b.groups["body"]]).query(at, k=6)[1]
        part = Part(at, faces, self.b.weights[self.b.groups["body"]][near].mean(1))
        if (part.normals() * way.reshape(-1, 3)).sum() < 0:
            part.faces = [f[::-1] for f in part.faces]
        part.shade = (.74 + .26 * fold).ravel()
        clear(part, np.vstack([p.at for p in self.parts if p.piece == "always"]), .004 * k, 2)
        self.add(wrap_uv(hem(part.dyed(layer, tint), .006)), piece)
        if tails:
            front = part.at[(np.abs(part.at[:, 0]) < .015 * k) & (part.at[:, 1] < 0)]
            c = front[np.argmin(front[:, 2])] + [0, -.004 * k, .008 * k]
            for side in (-1, 1):
                pts, faces = [], []
                for r in range(7):
                    t = r / 6
                    for q in range(4):
                        u = q / 3 - .5
                        width = (.012 + .040 * t) * k
                        drop = c + [side * (.008 + .030 * t) * k + u * width, -.006 * k * math.sin(t * 2.4) - .004 * k * math.cos(u * 5) + .030 * k * t, -.085 * k * t - .010 * k * abs(u) * t]
                        pts.append(drop)
                faces = [(r * 4 + q, r * 4 + q + 1, r * 4 + q + 5, r * 4 + q + 4) for r in range(6) for q in range(3)]
                w = np.zeros((len(pts), len(BONES)))
                w[:, B["spine_03"]] = 1
                tail = Part(np.array(pts), faces, w, None, layer, tint)
                if tail.normals()[:, 1].mean() > 0:
                    tail.faces = [f[::-1] for f in tail.faces]
                tail.hang = np.repeat(np.linspace(0, .22, 7), 4)
                tail.at[:, 1] -= .005 * k
                self.add(wrap_uv(tail), piece)
            knot = lathe([(.002, .002, c + [0, -.013 * k, .004 * k])], 8, "spine_03", layer, tint, piece)
            ball = [(c + np.array([.013 * k * math.sin(p) * math.cos(a), -.004 * k + .010 * k * math.sin(p) * math.sin(a), .012 * k * math.cos(p)])) for p in np.linspace(.2, 2.94, 5) for a in np.arange(8) * math.pi / 4]
            faces = [(i * 8 + q, (i + 1) * 8 + q, (i + 1) * 8 + (q + 1) % 8, i * 8 + (q + 1) % 8) for i in range(4) for q in range(8)]
            w = np.zeros((40, len(BONES))); w[:, B["spine_03"]] = 1
            self.add(wrap_uv(Part(np.array(ball), faces, w, None, layer, tint)), piece)

    def shawl(self, layer, tint, under, piece="shawl", down=.20, seed=9, grow=.05, stiff=.35, open_in_front=True, high=.028):
        """A wide cloth over shoulders and upper arms, crossed on the breast."""
        k, j = self.k, self.j
        edge = self.neck - down * k - .55 * np.clip(self.y, 0, 1) + .10 * np.abs(self.x)
        pick = (self.trunk | self.b.is_in("upperarm") | (self.b.is_in("lowerarm") & (self.fore < .1)) | self.b.is_in("neck_01")) & (self.z > edge) & (self.z < self.neck + high * k)
        part = even_rim(self.b.surface("helper-tights", pick, 2), 20)
        n = part.normals()
        part.at = part.at + n * .030 * k
        soften(part, 12)
        # Clear of all it lies on.
        from scipy.spatial import cKDTree
        top = np.vstack([p.at for p in under])
        d, i = cKDTree(top).query(part.at, k=6)
        n = part.normals()
        lift = np.clip(((top[i] - part.at[:, None]) * n[:, None]).sum(2).max(1), -.01 * k, .06 * k)
        part.at = part.at + n * (lift + .010 * k + .006 * k * smooth_noise(part.at, .07 * k, seed))[:, None]
        cut = part.at.copy()
        rim = np.unique(rim_of(part))
        pins = np.zeros(len(part.at))
        pins[rim[part.at[rim, 2] > self.neck - .03 * k]] = 1
        front = (part.at[:, 1] < 0) & (np.abs(part.at[:, 0]) < .03 * k) & (part.at[:, 2] < self.neck - .06 * k)
        pins[front] = .8
        part.at = drape(self.cache, part.at, part.faces, pins, [self.figure, *map(surface_of, under)], grow=grow, stiff=stiff, mass=.4, frames=30)
        soften(part, 1)
        low = np.clip((self.neck - .05 * k - part.at[:, 2]) / (.30 * k), 0, 1)
        part.hang = low ** 2 * .25
        part.dyed(layer, tint)
        # Two halves laid over each other: a fold line down the breast.
        lap = np.exp(-((part.at[:, 0] - .35 * (self.neck - part.at[:, 2] - .05 * k)) / (.010 * k)) ** 2) * (part.at[:, 1] < 0)
        part.at = part.at - part.normals() * (.006 * k * lap)[:, None]
        part.shade = 1 - .45 * lap
        return self.add(wrap_uv(hem(part), shape=np.vstack([cut, cut[self._rim(part)]])), piece)

    # On the head.
    def skull(self):
        b, j = self.b, self.j
        ears, brow = j["head"], b.crown
        s = b.at[b.is_in("head") & b.groups["body"] & (self.z > ears[2] + .62 * (brow[2] - ears[2]))]
        lo, hi = s.min(0), s.max(0)
        return (lo + hi) / 2, (hi[0] - lo[0]) / 2, (hi[1] - lo[1]) / 2, lo[2], hi[2]

    def brimmed(self, wide, high, wobble, layer, tint, piece, seed, droop=.0, crown=.92):
        mid, rx, ry, low, _ = self.skull()
        k = self.k
        c = lambda h, back=0.0: (mid[0], mid[1] + back * k, low + h * k)
        steps = np.linspace(0, 1, 7)
        under = [(rx * (1.12 + (wide - 1.12) * t), ry * (1.10 + (wide * .95 - 1.10) * t), c(.020 - droop * t * t - .004)) for t in steps]
        over = [(rx * (wide - (wide - 1.16) * t), ry * (wide * .95 - (wide * .95 - 1.14) * t), c(.020 - droop * (1 - t) ** 2 + .003)) for t in steps]
        top = [(rx * 1.15, ry * 1.13, c(.030)), (rx * 1.13, ry * 1.12, c(high * .6)), (rx * 1.10 * crown, ry * 1.09 * crown, c(high)),
               (rx * .98 * crown, ry * .97 * crown, c(high + .022)), (rx * .62, ry * .62, c(high + .034)), (rx * .25, ry * .25, c(high + .030)), (.002, .002, c(high + .029))]
        hat = lathe(under + over + top, 40, "head", layer, tint, piece, wobble, seed)
        a = np.tile(np.arange(40) * 2 * math.pi / 40, len(under + over + top))
        level = np.repeat(np.arange(len(under + over + top)), 40)
        # A felt that has been wet and sat on.
        dent = smooth_noise(hat.at, .10 * k, seed)
        hat.at = hat.at + np.stack([np.cos(a), np.sin(a), np.zeros_like(a)], 1) * (.004 * k * dent * (level > 13))[:, None]
        hat.shade = np.where(level < 7, .45, np.where(level == 14, .6, 1.0))
        hat.wear = np.where((level > 5) & (level < 9), .7, .2)
        self.add(wrap_uv(hat), piece)
        band = lathe([(rx * 1.165, ry * 1.145, c(.026)), (rx * 1.17, ry * 1.15, c(.030)), (rx * 1.165, ry * 1.15, c(.046)), (rx * 1.14, ry * 1.13, c(.050))], 32, "head", WOOL, BOOTS, piece, 0, seed)
        self.add(wrap_uv(band), piece)

    def fur_cap(self, piece, tint_top, tall, seed, layer_top=WOOL):
        mid, rx, ry, low, _ = self.skull()
        k = self.k
        c = lambda h: (mid[0], mid[1] + .004 * k, low + h * k)
        ring = lambda wide, h: (rx * wide, ry * wide * .98, c(h))
        band = lathe([ring(1.06, .002), ring(1.24, -.004), ring(1.37, .010), ring(1.40, .028), ring(1.34, .046), ring(1.16, .056)], 40, "head", FUR, BOOTS, piece, .02, seed)
        band.at += band.normals() * (.006 * k * smooth_noise(band.at, .03 * k, seed))[:, None]
        band.shade = np.repeat([.4, .7, .95, 1, 1, .8], 40)
        top = lathe([ring(1.16, .046), ring(1.25, .068), ring(1.20, .092), ring(1.02, .114 if tall else .104), ring(.6, .130 if tall else .114), ring(.2, .135 if tall else .117), (.002, .002, c(.136 if tall else .118))],
                    40, "head", layer_top, tint_top, piece, .04, seed + 1)
        top.at += top.normals() * (.006 * k * smooth_noise(top.at, .05 * k, seed + 2))[:, None]
        top.shade = np.repeat([.55, .9, 1, 1, 1, 1, 1], 40)
        self.add(wrap_uv(band), piece)
        self.add(wrap_uv(top), piece)

    def knit_cap(self, piece, tint, seed):
        mid, rx, ry, low, _ = self.skull()
        k = self.k
        c = lambda h, b=0.0: (mid[0], mid[1] + b * k, low + h * k)
        rings = [(rx * 1.06, ry * 1.05, c(-.006)), (rx * 1.13, ry * 1.12, c(-.010)), (rx * 1.17, ry * 1.15, c(.004)), (rx * 1.17, ry * 1.15, c(.024)), (rx * 1.11, ry * 1.10, c(.030)),
                 (rx * 1.13, ry * 1.12, c(.046)), (rx * 1.10, ry * 1.09, c(.070, .004)), (rx * .95, ry * .95, c(.094, .010)), (rx * .66, ry * .68, c(.112, .020)), (rx * .34, ry * .36, c(.121, .030)), (rx * .10, ry * .10, c(.123, .036)), (.002, .002, c(.122, .037))]
        cap = lathe(rings, 40, "head", KNIT, tint, piece, .02, seed)
        cap.at += cap.normals() * (.005 * k * smooth_noise(cap.at, .045 * k, seed))[:, None]
        cap.shade = np.repeat([.4, .7, 1, .95, .55, .9, 1, 1, 1, 1, 1, 1], 40)
        self.add(wrap_uv(cap), piece)

    def turban(self, layer, tint, piece, seed):
        """A long cloth wound about the head in slanting turns."""
        mid, rx, ry, low, _ = self.skull()
        k, sides, rows = self.k, 72, 26
        rng = np.random.default_rng(seed)
        lean, turns = rng.uniform(.010, .020) * k, rng.uniform(4.2, 5.2)
        at, shade = [], []
        for i in range(rows):
            t = i / (rows - 1)
            bulge = 1.10 + .40 * math.sin(math.pi * min(t * 1.25 + .06, 1)) if t < .72 else 1.27 * math.cos((t - .72) / .28 * math.pi / 2) + .02
            for q in range(sides):
                a = 2 * math.pi * q / sides
                phase = turns * t + .25 * math.sin(a + seed) + .10 * math.sin(2 * a + 1)
                # Each turn lies over the one before it: a slope, then an edge.
                saw = phase % 1
                step = saw if saw < .85 else (1 - saw) / .15 * .85
                r = bulge * (1 + .055 * step * (t < .92)) + .010 * math.sin(phase * 25) * .4
                at.append((mid[0] + rx * r * math.cos(a), mid[1] + ry * r * math.sin(a), low - .012 * k + .132 * k * t ** .9 + lean * math.sin(a + 1.2 * seed)))
                shade.append(.45 + .6 * step)
        faces = [(i * sides + q, i * sides + (q + 1) % sides, (i + 1) * sides + (q + 1) % sides, (i + 1) * sides + q) for i in range(rows - 1) for q in range(sides)]
        w = np.zeros((len(at), len(BONES)))
        w[:, B["head"]] = 1
        part = Part(at, faces, w, None, layer, tint)
        part.shade = np.clip(np.array(shade), .4, 1)
        self.add(wrap_uv(part), piece)

    def hood(self, layer, tint, piece, veil, seed, over):
        """One cloth over the hair and about the neck, leaving the face free; it falls on the shoulders."""
        b, k, j = self.b, self.k, self.j
        mid, rx, ry, low, top = self.skull()
        chin = j["head"][2] - .035 * k
        ears = j["head"][2]
        base = self.neck + (.0 if veil else .012) * k
        heights = np.concatenate([np.linspace(top + .004, top - .03 * k, 6), np.linspace(top - .04 * k, base, 26)])
        sides = 84
        under = b.at[b.groups["body"] & (b.is_in("head") | b.is_in("neck_01"))]
        line = lambda z: np.array([mid[0], np.interp(z, [self.neck, low], [j["neck_01"][1] - .005 * k, mid[1]])])
        gap = lambda z: np.interp(z, [chin - .012 * k, chin + .010 * k, ears + .03 * k, low + .008 * k, low + .026 * k], [0, .62, .95, .90, 0] if veil else [0, .80, 1.15, 1.05, 0])
        a = np.arange(sides) * 2 * math.pi / sides
        pts, last = [], None
        for z in heights:
            c = line(z)
            near = under[np.abs(under[:, 2] - z) < .012 * k][:, :2] - c
            angle, r = np.arctan2(near[:, 0], -near[:, 1]), np.hypot(*near.T)
            far = np.array([max(r[np.abs((angle - q + math.pi) % (2 * math.pi) - math.pi) < .2], default=0) for q in a])
            far[far == 0] = far.max()
            if last is not None:
                far = np.maximum(far, last * .972)
            for _ in range(3):
                far = np.maximum(far, (np.roll(far, 1) + np.roll(far, -1)) / 2)
            last = far
            fold = .0035 * np.sin(a * 9 + (top - z) * 60 + seed) * np.clip((top - .05 * k - z) / (.1 * k), 0, 1) * (np.cos(a) < .3)
            for q in range(sides):
                rr = far[q] + .012 * k + fold[q] * k
                pts.append((c[0] + rr * math.sin(a[q]), c[1] - rr * math.cos(a[q]), z))
        pts = np.array(pts)
        inside = np.array([min(a[q], 2 * math.pi - a[q]) < gap(z) for z in heights for q in range(sides)])
        faces = [(i * sides + q, (i + 1) * sides + q, (i + 1) * sides + (q + 1) % sides, i * sides + (q + 1) % sides) for i in range(len(heights) - 1) for q in range(sides)]
        faces = [f for f in faces if not any(inside[v] for v in f)]
        n = len(pts)
        # Closed over the crown.
        pts = np.vstack([pts, [[mid[0], mid[1], top + .016 * k]]])
        faces += [(n, q, (q + 1) % sides) for q in range(sides)]
        body_at = b.at[b.groups["body"]]
        from scipy.spatial import cKDTree
        _, near = cKDTree(body_at).query(pts)
        ids = np.nonzero(b.groups["body"])[0][near]
        part = Part(pts, faces, b.weights[ids])
        part.src = ids
        part = part.keep(faces)
        even_rim(part, 8)
        soften(part, 2)
        out = part.at - np.array([[*line(z), z] for z in part.at[:, 2]])
        if (part.normals() * out).sum() < 0:
            part.faces = [f[::-1] for f in part.faces]
        part.at += part.normals() * (.0025 * k * smooth_noise(part.at * [1, 1, .6], .05 * k, seed))[:, None]
        self.add(wrap_uv(hem(part.dyed(layer, tint), .008)), piece, HOOD)

    def linen_cap(self, piece, tint, seed):
        """A cap over the hair, gathered behind, with a frill about the face."""
        mid, rx, ry, low, top = self.skull()
        b, k, ears = self.b, self.k, self.j["head"][2]
        face_y = self.j["head"][1] - .030 * k
        pick = b.groups["body"] & b.is_in("head") & (self.z > ears + .010 * k) & ((self.y > face_y) | (self.z > low + .022 * k))
        cap = b.surface("body", pick, 1)
        even_rim(cap, 20)
        soften(cap, 14)
        rim = np.unique(rim_of(cap))
        near = np.sqrt(np.min(((cap.at[:, None] - cap.at[rim][None]) ** 2).sum(2), 1))
        full = np.clip(near / (.05 * k), 0, 1) ** .5
        back = np.clip((cap.at[:, 1] - mid[1]) / ry, 0, 1)
        turn = np.arctan2(cap.at[:, 0] - mid[0], cap.at[:, 2] - low)
        gather = np.sin(turn * 34) * np.exp(-((near - .010 * k) / (.022 * k)) ** 2)
        cap.at += cap.normals() * ((.012 + .014 * full + .012 * back * full + .0018 * gather + .003 * smooth_noise(cap.at, .05 * k, seed)) * k)[:, None]
        cap.shade = np.clip(1 + .20 * gather - .1, .5, 1)
        self.add(wrap_uv(hem(cap.dyed(LINEN, tint), .004)), piece)
        # The frill: a narrow strip standing out from the rim.
        order = self.loop(cap)
        if order is not None:
            p = cap.at[order]
            n = cap.normals()[order]
            m = len(p)
            wave = np.sin(np.arange(m) / m * 2 * math.pi * 40)
            way = p - (mid + [0, .03 * k, 0])
            way = way / np.linalg.norm(way, axis=1, keepdims=True)
            fwd = np.array([0, -1.0, 0]) * .8 + way * .5
            outer = p + fwd * .016 * k * (p[:, 1:2] < mid[1]) + n * (.0035 * k * wave)[:, None]
            pts = np.vstack([p, outer])
            faces = [(i, (i + 1) % m, m + (i + 1) % m, m + i) for i in range(m)]
            w = np.zeros((2 * m, len(BONES))); w[:, B["head"]] = 1
            frill = Part(pts, faces, w, None, LINEN, tint)
            frill.src = np.append(cap.src[order], cap.src[order])
            frill.shade = np.append(np.full(m, .75), .85 + .15 * wave)
            self.add(wrap_uv(frill), piece)

    @staticmethod
    def loop(part):
        """The longest open edge, in order."""
        step = {}
        for e in edges_of(part.faces).values():
            if len(e) == 1:
                step[e[0][0]] = e[0][1]
        best = []
        while step:
            first = v = next(iter(step))
            ring = []
            while v in step:
                ring.append(v)
                v = step.pop(v)
            if v == first and len(ring) > len(best):
                best = ring
        return np.array(best) if best else None


# ---------------------------------------------------------------- what each people wears

def carried(parts, old, new):
    """The clothes of one body on another of the same kind, folds and all: every point keeps its place
    against the skin near it, at the other's size."""
    from scipy.spatial import cKDTree
    skin = old.groups["body"] & ~old.is_in("hand")
    crown = lambda b: b.crown[2] - b.joint[B["head"]][2]
    out = []
    for p in parts:
        bones = np.nonzero(p.weights.sum(0) > .01 * len(p.at))[0]
        ids = np.nonzero(skin & np.isin(old.main, bones))[0]
        d, near = cKDTree(old.at[ids]).query(p.at, k=24)
        w = 1 / (d + .012) ** 2
        w /= w.sum(1, keepdims=True)
        size = crown(new) / crown(old) if list(bones) == [B["head"]] else new.k / old.k
        q = p.like((w[:, :, None] * (new.at[ids[near]] + (p.at[:, None] - old.at[ids[near]]) * size)).sum(1), p.faces)
        q.normal = None
        out.append(q)
    return out


def dress(body, cache, land):
    """All that can be on a figure of this land, hung on `body`: the grown man or woman of the valley,
    for every land, so that a garment two peoples share is hung once. `always` covers trunk, arms and legs."""
    t = Tailor(body, cache)
    {"valley": valley, "desert": desert, "woods": woods, "snow": snow}[land](t, body.spec["sex"] == 1)
    follow(t.parts, next(p for p in t.parts if p.tier == SHIRT and not p.swings))
    return t.parts


def follow(parts, main):
    """All that lies on trunk and arms moves as the shirt under it does, or it would come through."""
    from scipy.spatial import cKDTree
    tree, n = cKDTree(main.at), main.normals()
    head = [B[b] for b in ("neck_01", "head")]
    of_arms = [B[b + s] for b in ("upperarm", "lowerarm", "hand") for s in ("_l", "_r")]
    # Broad folds in the armpit instead of a crease.
    every = np.array(list(edges_of(main.faces)), int)
    for _ in range(5):
        main.weights = average(main.weights, every) * .5 + main.weights * .5
    main.weights /= main.weights.sum(1, keepdims=True)
    share = main.weights[:, of_arms].sum(1)
    for p in parts:
        if p is main or p.tier in (HOSE, BREECHES) or p.weights[:, head].sum(1).mean() > .5:
            continue
        d, i = tree.query(p.at, k=24)
        same = (np.einsum("vkj,vj->vk", n[i], p.normals()) > .3) & (np.abs(share[i] - p.weights[:, of_arms].sum(1)[:, None]) < .6)
        w = np.where(same, 1, .001) / (d + .004) ** 2
        w = (w[:, :, None] * main.weights[i]).sum(1) / w.sum(1, keepdims=True)
        # Where the shirt ends, by its own bones.
        far = np.clip((d[:, :1] - .05) / .04, 0, 1)
        if p.swings:
            far = np.maximum(far, np.clip((p.at[:, 2:].max() - .02 - p.at[:, 2:]) / .09, 0, 1))
        own = p.weights[:, of_arms].sum(1)
        p.weights = w * (1 - far) + p.weights * far
        if own.max() < .98:
            # What has no sleeves is not lifted by the sleeve beside it.
            arm = p.weights[:, of_arms].sum(1)
            less = np.minimum(arm, own + .05)
            p.weights[:, of_arms] *= (less / np.maximum(arm, 1e-6))[:, None]
            p.weights[:, B["spine_03"]] += arm - less
    # What ends at the hips goes with them, not with a leg.
    for p in parts:
        if p.tier in (SHIRT, SHELL, BELT, *TIERS.values()) and not p.swings:
            legs = [B[b + s] for b in ("thigh", "calf") for s in ("_l", "_r")]
            p.weights[:, B["pelvis"]] += .7 * p.weights[:, legs].sum(1)
            p.weights[:, legs] *= .3
        # And no arm lifts a skirt.
        if p.swings or p.tier in (BREECHES, SKIRT):
            p.weights[:, B["pelvis"]] += p.weights[:, of_arms].sum(1)
            p.weights[:, of_arms] = 0


def joined_lists(parts):
    at, faces = joined(parts)
    return at.tolist(), [list(map(int, f)) for f in faces]


# Garments that more than one people wears.
def breeches_and_hose(t, hose, tint, wound=False):
    b = t.add(t.breeches(WOOL, LOWER))
    for h in t.hose(hose, tint, wound=wound):
        t.add(h)
    return b


def shirt_of(t, man, layer, tint):
    """Tucked in at the waist and full above it."""
    low = t.waist - .05 * t.k
    return t.add(t.upper(low, .985, .009, .022, .11, .03, layer, tint, seed=1) if man else
                 t.upper(low, .985, .008, .020, .11, .03, layer, tint, seed=11))


def vest_of(t, low, neck, slant, layer, tint, off, piece="vest", grow=.015, stiff=.45, apron=False):
    """A close garment without sleeves from `low` to `neck` under the neck, and lower in front."""
    b, k = t.b, t.k
    x, y, z = b.at.T
    free = (z > t.neck - neck * k - slant * np.clip(-y - .02, 0, 1)) | (b.weights[:, [B["upperarm_l"], B["upperarm_r"]]].sum(1) > .42)
    if apron:
        free |= (np.abs(x) > .125 * k) & (z > t.waist + .16 * k)
    vest = t.upper(low, None, off, .006, grow, stiff, layer, tint, seed=6, mass=.4, cut_out=free)
    if piece == "always":
        vest.tier = SHELL
    return t.add(vest, piece)


def coat_of(t, man, layer, tint, breeches=None, buttons=True):
    k = t.k
    if man:
        coat = t.upper(t.waist - .02 * k, .97, .024, .010, .02, .40, layer, tint, seed=4, mass=.45)
        t.add(t.skirt(t.waist + .01 * k, t.knee + .06 * k, 1.25, layer, tint, [breeches], gap=.10, seed=3, folds=9, stiff=.9, mass=.5,
                      flare=.55, cols=110, off=.034), "coat")
    else:
        coat = t.upper(t.waist - .05 * k, .95, .020, .009, .02, .25, layer, tint, seed=14, mass=.4)
    t.add(coat, "coat")
    if buttons:
        t.buttons(coat, t.waist - .01 * k, t.neck - .06 * k, .055 if man else .045, LEATHER, BOOTS, "coat")
    return coat


def fleece_of(t):
    return vest_of(t, t.hip + .01 * t.k, .015, .2, FUR, SECOND, .026)


def bands(t, part, low, high, piece="always"):
    """A woven band sewn along a rim."""
    at = part.at
    faces = [f for f in part.faces if all(low <= at[v][2] <= high for v in f)]
    if faces:
        out = part.like(at + part.normals() * .009, faces).keep(faces)
        out.uv *= FABRIC_M[part.layer] / FABRIC_M[KNIT]
        out.tier = BELT
        t.add(out.dyed(KNIT, HAT), piece)


def banded(t, skirt, two=True):
    rim = skirt.at[:, 2].min()
    bands(t, skirt, rim - .01, rim + .050 * t.k)
    if two:
        bands(t, skirt, rim + .064 * t.k, rim + .080 * t.k)


def leather_apron(t, under):
    t.add(t.skirt(t.waist + .01 * t.k, t.knee - .04 * t.k, 1.02, LEATHER, BOOTS, under, half=1.15, seed=6, folds=5, stiff=.5, mass=.6, cols=60, flare=.05), "apron")


def linen_apron(t, skirt):
    k = t.k
    t.add(t.skirt(t.waist, t.knee - .10 * k, 1.35, LINEN, WHITE, [skirt], half=1.25, seed=7, folds=12, stiff=.12, mass=.22, cols=84), "apron")


def valley(t, man):
    k = t.k
    if man:
        b = breeches_and_hose(t, KNIT, WHITE)
        shirt = shirt_of(t, man, LINEN, WHITE)
        t.cuffs(LINEN, WHITE, .008)
        t.add(t.band(t.waist - .006 * k, .040, .003, WOOL, LOWER, [b]))
        vest = vest_of(t, t.hip + .01 * k, .015, .22, WOOL, SECOND, .020)
        t.buttons(vest, t.hip + .06 * k, t.neck - .13 * k, .048, LEATHER, BOOTS, "vest")
        t.neckcloth(LINEN, HAT, shirt, "neckcloth", low=.035)
        coat_of(t, man, WOOL, COAT, b)
        leather_apron(t, [b, shirt])
        t.brimmed(1.75, .072, .05, WOOL, HAT, "hat", 3, droop=.012)
        t.brimmed(2.05, .080, .03, STRAW, AS_IS, "second_hat", 5, droop=.016)
        t.knit_cap("cap", SECOND, 7)
        return
    skirt = t.add(t.skirt(t.waist, t.ankle + .02 * k, 1.9, WOOL, LOWER, seed=2))
    for h in t.hose(KNIT, WHITE):
        t.add(h)
    shift = shirt_of(t, man, LINEN, WHITE)
    t.cuffs(LINEN, WHITE, .008)
    bodice = vest_of(t, t.waist - .035 * k, .045, .35, WOOL, COAT, .014, "always")
    t.buttons(bodice, t.waist + .02 * k, t.neck - .13 * k, .032, LEATHER, BOOTS, "always", side=0)
    coat_of(t, man, WOOL, SECOND)
    linen_apron(t, skirt)
    t.add(t.band(t.waist, .030, .004, LINEN, WHITE, [skirt, shift, bodice]), "apron")
    t.neckcloth(LINEN, WHITE, shift, "neckcloth", low=.10, tails=True)
    t.shawl(WOOL, HAT, [shift])
    t.brimmed(2.0, .055, .03, STRAW, AS_IS, "second_hat", 5, droop=.020)
    t.linen_cap("cap", WHITE, 3)


def desert(t, man):
    k = t.k
    for h in t.hose(LINEN, WHITE, loose=.004, high=.12):
        t.add(h)
    low = t.ankle + (.16 if man else .05) * k
    trousers = t.add(t.breeches(LINEN, WHITE, t.knee - .20 * k, .034, .10))
    skirt = t.add(t.skirt(t.waist, low, 1.55, LINEN, COAT, [trousers], seed=4, folds=17, stiff=.25, mass=.32))
    robe = t.add(t.upper(t.waist - .04 * k, .90, .010, .042, .14, .03, LINEN, COAT, seed=3, high=.016))
    sash = t.add(t.band(t.waist, .085, .012, WOOL, SECOND, [skirt, robe], loose=.004, rows=9, slant=.008))
    t.add(t.upper(t.waist - .03 * k, .80, .034, .036, .10, .20, WOOL, LOWER, seed=8, mass=.4,
                  open_front=lambda z: .045 * k + .10 * np.clip(t.neck - z, 0, 1)), "coat")
    t.add(t.skirt(t.waist, low + .10 * k, 1.5, WOOL, LOWER, [skirt, sash], gap=.42, seed=9, folds=11, stiff=.4, mass=.4, cols=120, off=.016), "coat")
    t.shawl(WOOL, LOWER, [robe], down=.22)
    t.neckcloth(LINEN, HAT, robe, "neckcloth", low=.09, high=.05, off=.018, tails=False, rounds=8)
    if man:
        t.turban(LINEN, HAT, "hat", 4)
        t.knit_cap("cap", HAT, 6)
    else:
        t.hood(LINEN, HAT, "cap", True, 5, robe)
        t.hood(LINEN, HAT, "hat", False, 9, robe)
        t.add(t.skirt(t.waist, t.knee - .05 * k, 1.2, WOOL, SECOND, [skirt, sash], half=1.1, seed=7, folds=9, stiff=.2, mass=.3, cols=70), "apron")


def tunic_skirt(t, layer, tint, breeches):
    return t.add(t.skirt(t.waist, t.knee + .10 * t.k, 1.3, layer, tint, [breeches], seed=2, folds=14, stiff=.18, mass=.3, frames=32))


def woods(t, man):
    k = t.k
    if man:
        b = breeches_and_hose(t, WOOL, WHITE, wound=True)
        skirt, top = tunic_skirt(t, LINEN, WHITE, b), shirt_of(t, man, LINEN, WHITE)
        banded(t, skirt)
        t.cuffs(KNIT, HAT, .011)
        t.add(t.band(t.waist, .046, .006, KNIT, HAT, [skirt, top]))
        fleece_of(t)
        coat_of(t, man, WOOL, COAT, b)
        t.neckcloth(WOOL, HAT, top, "neckcloth")
        leather_apron(t, [skirt, top])
        t.brimmed(1.6, .085, .05, WOOL, LOWER, "hat", 3, droop=.008)
        t.fur_cap("second_hat", BOOTS, False, 5, FUR)
        t.knit_cap("cap", COAT, 7)
        return
    skirt = t.add(t.skirt(t.waist, t.ankle + .02 * k, 1.9, WOOL, COAT, seed=2))
    banded(t, skirt, False)
    for h in t.hose(WOOL, WHITE, wound=True):
        t.add(h)
    shirt = shirt_of(t, man, LINEN, WHITE)
    t.cuffs(KNIT, HAT, .010)
    top = vest_of(t, t.waist - .03 * k, .02, .45, WOOL, COAT, .016, "always", apron=True)
    t.add(t.band(t.waist, .034, .005, KNIT, HAT, [skirt, shirt, top]))
    coat_of(t, man, WOOL, LOWER)
    linen_apron(t, skirt)
    t.shawl(WOOL, SECOND, [shirt])
    t.neckcloth(LINEN, HAT, shirt, "neckcloth", low=.09)
    t.hood(LINEN, HAT, "cap", False, 5, shirt)
    t.knit_cap("hat", SECOND, 9)


def snow(t, man):
    k = t.k
    if man:
        b = breeches_and_hose(t, WOOL, LOWER, wound=True)
        skirt = tunic_skirt(t, WOOL, COAT, b)
    else:
        b = None
        under = t.add(t.skirt(t.waist, t.ankle + .02 * k, 1.9, WOOL, LOWER, seed=2))
        under.tier = SHIRT
        for h in t.hose(WOOL, WHITE):
            t.add(h)
        skirt = t.add(t.skirt(t.waist, t.knee - .10 * k, 1.6, WOOL, COAT, [under], seed=5, folds=19, stiff=.18, mass=.3, frames=32))
    top = shirt_of(t, man, WOOL, COAT)
    banded(t, skirt)
    t.cuffs(KNIT, HAT, .011)
    t.neckcloth(WOOL, HAT, top, "neckcloth", low=.05 if man else .09, tails=not man)
    t.add(t.band(t.waist, .050, .008, LEATHER if man else KNIT, BOOTS if man else HAT, [skirt, top]))
    fleece_of(t)
    coat_of(t, man, FUR, SECOND, b, buttons=False)
    t.shawl(WOOL, HAT, [top], **({"down": .19} if man else {}))
    t.fur_cap("hat", COAT, man, 5 if man else 6)
    if man:
        t.knit_cap("cap", HAT, 7)
    else:
        t.hood(WOOL, HAT, "cap", False, 5, top)
