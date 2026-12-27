"""Bodies for `people.py`: MakeHuman figures set into the pose they stand in, and the
surfaces everything else is cut from. The standing pose is the resting pose of the
exported skeleton, so that cloth hung on it keeps its folds.

MakeHuman's axes: z up, facing -y, metres. The game's: y up, facing -z.
"""
import gzip, math
from pathlib import Path

import numpy as np

RIG = ["pelvis", "spine_01", "spine_02", "spine_03", "neck_01", "head",
       "clavicle_l", "upperarm_l", "lowerarm_l", "hand_l", "clavicle_r", "upperarm_r", "lowerarm_r", "hand_r",
       "thigh_l", "calf_l", "foot_l", "ball_l", "thigh_r", "calf_r", "foot_r", "ball_r"]
# The eyes turn by themselves; figures/skeleton.rs has the same order.
BONES = RIG + ["eye_l", "eye_r"]
B = {n: i for i, n in enumerate(BONES)}
PARENT = [-1, 0, 1, 2, 3, 4, 3, 6, 7, 8, 3, 10, 11, 12, 0, 14, 15, 16, 0, 18, 19, 20, 5, 5]
FINGERS = ("index", "middle", "ring", "pinky")

# Texture layers of cloth, then what has pages or colours of its own; tints. See figures.wesl.
LINEN, WOOL, LEATHER, STRAW, FUR, KNIT = range(6)
SKIN, EYE, HAIR_CARD, FRINGE, PLAIN = 8, 9, 10, 11, 12
AS_IS, COAT, LOWER, WHITE, BOOTS, HAIR, HAT, SECOND = range(8)
IRON, WOOD = 14, 15
FABRIC_M = [0.35, 0.45, 0.5, 0.45, 0.40, 0.16]

# What of a figure can be left off; the same number in every land. figures/wardrobe.rs has the same.
PIECES = ["always", "vest", "coat", "apron", "neckcloth", "shawl", "hat", "second_hat", "cap", "sleeves",
          "crown_a", "rim_a", "crown_b", "rim_b", "beard_short", "beard_long", "moustache", "cloak", "belt", "tail_a", "tail_b"]
PIECE = {n: i for i, n in enumerate(PIECES)}
# What lies over what: 0 is next to the skin.
HOSE, SHIRT, BREECHES, SKIRT, SHELL, BELT = range(6)
TIERS = {"always": SHIRT, "vest": 6, "neckcloth": 7, "apron": 8, "coat": 9, "shawl": 10}
HAT_TIER, HOOD, IN_FRONT = 4, 12, 13


def rot(axis, a):
    axis = np.asarray(axis, float) / np.linalg.norm(axis)
    x, y, z = axis
    c, s = math.cos(a), math.sin(a)
    K = np.array([[0, -z, y], [z, 0, -x], [-y, x, 0]])
    return np.eye(3) + s * K + (1 - c) * K @ K


def align(a, b):
    a, b = a / np.linalg.norm(a), b / np.linalg.norm(b)
    v = np.cross(a, b)
    s = np.linalg.norm(v)
    return np.eye(3) if s < 1e-8 else rot(v / s, math.atan2(s, a @ b))


def game(a):
    return np.stack([-a[..., 0], a[..., 2], a[..., 1]], -1)


class Part:
    """Triangles with everything a vertex carries."""
    def __init__(self, at, faces, weights, uv=None, layer=0, tint=AS_IS, piece="always"):
        n = len(at)
        self.at, self.faces, self.weights = np.asarray(at, float), faces, weights
        self.uv = np.zeros((n, 2)) if uv is None else uv
        self.layer, self.tint, self.piece = layer, tint, piece
        self.shade, self.hang, self.wear = np.ones(n), np.zeros(n), np.zeros(n)
        # The body vertex it moves with when faces and hands change shape; -1 is none.
        self.src = np.full(n, -1)
        # What lies over it, by `people_layers.settle`: a bit for each piece that does, and by what
        # it is moved in under them; and for each face the pieces that hide it altogether.
        self.under, self.shift, self.hidden = np.zeros(n, int), np.zeros((n, 3)), None
        # Edges that are turned in, 1 at a vertex.
        self.turned = np.zeros(n)
        # Which lies over which, see TIERS; and whether it hangs from the waist or follows the legs.
        self.tier, self.swings = None, False
        self.normal, self.keep_share = None, 1.0

    def like(self, at, faces, pick=slice(None)):
        out = Part(at, faces, self.weights[pick], self.uv[pick], self.layer, self.tint, self.piece)
        for f in ("shade", "hang", "wear", "src", "turned"):
            setattr(out, f, getattr(self, f)[pick])
        out.tier, out.swings = self.tier, self.swings
        out.normal = None if self.normal is None else self.normal[pick]
        out.keep_share = self.keep_share
        return out

    def triangles(self):
        return np.array([(f[0], f[i], f[i + 1]) for f in self.faces for i in range(1, len(f) - 1)], int).reshape(-1, 3)

    def normals(self):
        if self.normal is not None:
            return self.normal
        return normals(self.at, self.triangles())

    def keep(self, faces):
        """Only these faces, and only the vertices they use."""
        used = np.unique([v for f in faces for v in f]).astype(int)
        new = {o: i for i, o in enumerate(used)}
        return self.like(self.at[used], [tuple(new[v] for v in f) for f in faces], used)

    def dyed(self, layer, tint, piece=None):
        self.layer, self.tint = layer, tint
        self.piece = piece or self.piece
        return self


def normals(at, t):
    n = np.cross(at[t[:, 1]] - at[t[:, 0]], at[t[:, 2]] - at[t[:, 0]])
    out = np.zeros_like(at)
    for k in range(3):
        np.add.at(out, t[:, k], n)
    # Vertices that share a place share a normal, or seams would open.
    _, same = np.unique(np.round(at * 20000).astype(int), axis=0, return_inverse=True)
    total = np.zeros((same.max() + 1, 3))
    np.add.at(total, same.ravel(), out)
    out = total[same.ravel()]
    return out / np.maximum(np.linalg.norm(out, axis=1, keepdims=True), 1e-12)


def joined(parts):
    """One soup of positions and faces."""
    at, faces, base = [], [], 0
    for p in parts:
        at.append(p.at)
        faces += [tuple(v + base for v in f) for f in p.faces]
        base += len(p.at)
    return np.vstack(at), faces


# ---------------------------------------------------------------- the pose

def bend(root, l1, l2, target, pole):
    d = target - root
    n = np.linalg.norm(d)
    reach = min(max(n, abs(l1 - l2) + 1e-3), (l1 + l2) * .999)
    d = d / max(n, 1e-6)
    a = (l1 * l1 - l2 * l2 + reach * reach) / (2 * reach)
    h = math.sqrt(max(l1 * l1 - a * a, 0))
    p = pole - d * (pole @ d)
    p /= max(np.linalg.norm(p), 1e-6)
    return root + d * a + p * h, root + d * reach


def standing(joint, tip):
    """Matrices from MakeHuman's pose with the arms out to one with the arms down, in the game's axes."""
    J = {n: joint[B[n]] for n in RIG}
    R, T = {n: np.eye(3) for n in RIG}, dict(J)
    for s, x in (("l", -1), ("r", 1)):
        up, low, hand = "upperarm_" + s, "lowerarm_" + s, "hand_" + s
        l1, l2 = np.linalg.norm(J[low] - J[up]), np.linalg.norm(J[hand] - J[low])
        target = J[up] + np.array([.165 * x, -.955, -.10]) * (l1 + l2)
        elbow, wrist = bend(J[up], l1, l2, target, np.array([.5 * x, -.2, 1.0]))
        R[up], T[low] = align(J[low] - J[up], elbow - J[up]), elbow
        R[low], T[hand] = align(R[up] @ (J[hand] - J[low]), wrist - elbow) @ R[up], wrist
        R[hand] = align(R[low] @ (tip[s] - J[hand]), wrist - elbow + np.array([0, -.02, -.02])) @ R[low]
        thigh, calf, foot, ball = (n + s for n in ("thigh_", "calf_", "foot_", "ball_"))
        l1, l2 = np.linalg.norm(J[calf] - J[thigh]), np.linalg.norm(J[foot] - J[calf])
        ankle = np.array([.115 * x * J["thigh_l"][1], J[foot][1], J[foot][2]])
        knee, end = bend(J[thigh], l1, l2, ankle, np.array([.12 * x, 0, -1.0]))
        R[thigh], T[calf] = align(J[calf] - J[thigh], knee - J[thigh]), knee
        R[calf], T[foot] = align(R[thigh] @ (J[foot] - J[calf]), end - knee) @ R[thigh], end
        T[ball] = T[foot] + (J[ball] - J[foot])
    out = np.zeros((len(BONES), 3, 4))
    for i, n in enumerate(BONES):
        n = n if n in R else "head"
        out[i, :, :3] = R[n]
        out[i, :, 3] = T[n] - R[n] @ J[n]
    return out


def posed(at, weights, moves):
    m = np.einsum("vb,bij->vij", weights, moves)
    a = np.einsum("vij,vj->vi", m[:, :, :3], game(at)) + m[:, :, 3]
    return np.stack([-a[:, 0], a[:, 2], a[:, 1]], -1)


# ---------------------------------------------------------------- bodies

def start_blender(work):
    import os
    os.environ["BLENDER_USER_RESOURCES"] = str(work / "user")
    import bpy
    import addon_utils
    bpy.ops.wm.read_factory_settings(use_empty=True)
    addon_utils.modules_refresh()
    addon_utils.enable("bl_ext.user_default.mpfb", default_set=True)


def bone_weights(ob):
    """Weights on our bones; fingers count as the hand."""
    to = {}
    for g in ob.vertex_groups:
        if g.name in B:
            to[g.index] = B[g.name]
        elif g.name.split("_")[0] in FINGERS + ("thumb",) and g.name[-2:] in ("_l", "_r"):
            to[g.index] = B["hand" + g.name[-2:]]
        elif g.name == "Root":
            to[g.index] = 0
    w = np.zeros((len(ob.data.vertices), len(BONES)))
    for v in ob.data.vertices:
        for g in v.groups:
            if g.group in to:
                w[v.index, to[g.group]] += g.weight
    w[w.sum(1) < 1e-6, B["head"]] = 1
    return w / w.sum(1, keepdims=True)


class Body:
    """`at` are all of MakeHuman's vertices, helpers too, in the standing pose. The bare body is
    only ever a thing that cloth lies on: what leaves here is head, neck and hands."""

    def __init__(self, work, spec, race):
        import bpy
        from bl_ext.user_default.mpfb.services.humanservice import HumanService
        from bl_ext.user_default.mpfb.services.targetservice import TargetService
        self.spec, self.work, self.service = spec, work, HumanService
        for ob in list(bpy.data.objects):
            bpy.data.objects.remove(ob)
        macro = TargetService.get_default_macro_info_dict()
        macro.update(gender=float(spec["sex"]), age=spec["age"], height=spec["height"], weight=spec["weight"],
                     muscle=spec["muscle"], cupsize=.40, firmness=.5)
        macro["race"] = dict(race)
        self.ob = HumanService.create_human(mask_helpers=False, macro_detail_dict=macro, scale=0.1)
        TargetService.bake_targets(self.ob)
        rig = HumanService.add_builtin_rig(self.ob, "game_engine")
        place = lambda b, end="head_local": np.array(rig.matrix_world @ getattr(rig.data.bones[b], end))
        names = {g.index: g.name for g in self.ob.vertex_groups}
        verts = self.ob.data.vertices
        self.groups, amount = {}, {}
        for v in verts:
            for g in v.groups:
                self.groups.setdefault(names[g.group], np.zeros(len(verts), bool))[v.index] = True
                amount.setdefault(names[g.group], np.zeros(len(verts)))[v.index] = g.weight
        flat = np.array([self.ob.matrix_world @ v.co for v in verts])
        weights = bone_weights(self.ob)
        hands = [self.fingers(flat, amount, place, a) for a in ((.20, .36, .24), (.98, 1.35, .85), (.08, .10, .06))]
        self.faces = [tuple(p.vertices) for p in self.ob.data.polygons]
        eye = {s: flat[self.groups[f"helper-{s}-eye"]] for s in "lr"}
        joint = np.vstack([[place(b) for b in RIG], [(e.min(0) + e.max(0)) / 2 for e in eye.values()]])
        crown = place("head", "tail_local")
        tip = {s: place("middle_01_" + s, "tail_local") for s in "lr"}
        moves = standing(game(joint), {s: game(t) for s, t in tip.items()})
        rested = [posed(h, weights, moves) for h in hands]
        self.ground = 0.0
        self.at, self.weights, self.moves = rested[0], weights, moves
        self.grip, self.open = rested[1] - rested[0], rested[2] - rested[0]
        self.joint = posed(joint, np.eye(len(BONES)), moves)
        self.tip = {s: posed(t[None], np.eye(len(BONES))[[B["hand_" + s]]], moves)[0] for s, t in tip.items()}
        self.crown = crown
        self.main = weights.argmax(1)
        self.k = crown[2] / 1.75
        self.ob.data.vertices.foreach_set("co", np.array([self.ob.matrix_world.inverted() @ __import__("mathutils").Vector(p)
                                                          for p in hands[0]]).ravel())
        self.ob.data.update()

    def fingers(self, at, amount, place, angles):
        """The spread fingers bent by these angles a joint."""
        move = np.zeros_like(at)
        for s in "lr":
            side = place(f"index_01_{s}") - place(f"pinky_01_{s}")
            side /= np.linalg.norm(side)
            along = place(f"middle_01_{s}", "tail_local") - place(f"middle_01_{s}")
            palm = np.cross(side, along)
            palm *= -np.sign(palm[0] * place(f"hand_{s}")[0]) / np.linalg.norm(palm)
            ahead = lambda name: place(f"{name}_01_{s}", "tail_local") - place(f"{name}_01_{s}")
            for f, finger in enumerate((*FINGERS, "thumb")):
                # A hand at rest holds its fingers together, and the thumb beside them.
                joint, goal = place(f"{finger}_01_{s}"), ahead("index" if finger == "thumb" else "middle")
                # The thumb also comes back from before the palm.
                a, b = (d if finger == "thumb" else d - palm * (d @ palm) for d in (ahead(finger), goal))
                across = np.cross(a / np.linalg.norm(a), b / np.linalg.norm(b))
                angle = math.asin(np.clip(np.linalg.norm(across), 0, 1)) * (.62 if finger == "thumb" else .75)
                R = rot(across, angle) if angle > 1e-4 else np.eye(3)
                T = joint - R @ joint
                for n, angle in enumerate(angles, 1):
                    name = f"{finger}_0{n}_{s}"
                    joint, along = place(name), place(name, "tail_local") - place(name)
                    if finger == "thumb":
                        angle *= .45
                        axis = np.cross(along, palm)
                    else:
                        # The little finger closes first.
                        angle *= .78 + .20 * f
                        axis = np.cross(along, palm)
                    turn = rot(axis, angle)
                    T = T + R @ (joint - turn @ joint)
                    R = R @ turn
                    w = amount.get(name)
                    if w is not None:
                        move += w[:, None] * (at @ R.T + T - at)
        return at + move

    def is_in(self, *bones):
        return np.isin(self.main, [B[b + s] for b in bones for s in ("", "_l", "_r") if b + s in B])

    def surface(self, group, pick, times=0):
        """A piece of the body or of a helper surface, subdivided `times`."""
        inside = self.groups[group] & pick
        faces = [f for f in self.faces if all(inside[v] for v in f)]
        part = Part(self.at, faces, self.weights)
        part.src = np.arange(len(self.at))
        return refine(part.keep(faces), times)

    def add(self, asset, kind, layer, tint):
        """A MakeHuman asset fitted to this body."""
        ob = self.service.add_mhclo_asset(str(self.work / "packs" / asset), self.ob, asset_type=kind, subdiv_levels=0,
                                          material_type="GAMEENGINE")
        part = split(ob, layer=layer, tint=tint)
        part.at = posed(part.at, part.weights, self.moves)
        # Image rows run downwards.
        part.uv = part.uv * [1, -1] + [0, 1]
        return part


def split(ob, pick=None, layer=0, tint=AS_IS, at=None):
    """An object's mesh split at its uv seams."""
    me = ob.data
    if at is None:
        at = np.array([ob.matrix_world @ v.co for v in me.vertices])
    weights = bone_weights(ob)
    uvs = me.uv_layers.active.data
    ids, faces, order, uv = {}, [], [], []
    for poly in me.polygons:
        vs = list(poly.vertices)
        if pick is not None and not all(pick[v] for v in vs):
            continue
        face = []
        for v, l in zip(vs, poly.loop_indices):
            t = tuple(np.round(uvs[l].uv, 5))
            if (v, t) not in ids:
                ids[v, t] = len(order)
                order.append(v)
                uv.append(t)
            face.append(ids[v, t])
        faces.append(tuple(face))
    part = Part(at[order], faces, weights[order], np.array(uv), layer, tint)
    part.src = np.array(order)
    return part


# ---------------------------------------------------------------- working on surfaces

def smooth_noise(at, size, seed):
    """Gentle bumps of about `size` metres, -1..1."""
    rng = np.random.default_rng(seed)
    out = np.zeros(len(at))
    for _ in range(7):
        d = rng.normal(size=3)
        out += np.sin(at @ (d / np.linalg.norm(d)) * 2 * math.pi / (size * rng.uniform(.7, 1.5)) + rng.uniform(0, 6.3))
    return out / 4


def refine(part, times=1):
    """Catmull-Clark subdivision that carries the weights along."""
    for _ in range(times):
        at, w, faces = part.at, part.weights, part.faces
        both = np.hstack([at, w])
        mids = np.array([both[list(f)].mean(0) for f in faces])
        edges = {}
        for i, f in enumerate(faces):
            for a, b in zip(f, f[1:] + f[:1]):
                edges.setdefault((min(a, b), max(a, b)), []).append(i)
        keys = list(edges)
        index = {k: i for i, k in enumerate(keys)}
        points = []
        rim, rims = np.zeros((len(at), both.shape[1])), np.zeros(len(at))
        for (a, b), fs in edges.items():
            middle = (both[a] + both[b]) / 2
            if len(fs) == 2:
                points.append((middle + mids[fs].mean(0)) / 2)
            else:
                points.append(middle)
                rim[a] += middle; rim[b] += middle
                rims[a] += 1; rims[b] += 1
        f_sum, e_sum = np.zeros_like(both), np.zeros_like(both)
        f_n, e_n = np.zeros(len(at)), np.zeros(len(at))
        for i, f in enumerate(faces):
            for v in f:
                f_sum[v] += mids[i]; f_n[v] += 1
        for a, b in keys:
            m = (both[a] + both[b]) / 2
            e_sum[a] += m; e_sum[b] += m
            e_n[a] += 1; e_n[b] += 1
        n = np.maximum(f_n, 1)[:, None]
        inner = (f_sum / n + 2 * e_sum / np.maximum(e_n, 1)[:, None] + (n - 3) * both) / n
        edge = (rim / np.maximum(rims, 1)[:, None] + both) / 2
        corners = np.where((rims > 0)[:, None], edge, inner)
        n0, n1 = len(at), len(at) + len(keys)
        new = np.vstack([corners, np.array(points), mids])
        quads = []
        for i, f in enumerate(faces):
            for k, v in enumerate(f):
                e = lambda a, b: n0 + index[min(a, b), max(a, b)]
                quads.append((v, e(v, f[(k + 1) % len(f)]), n1 + i, e(f[k - 1], v)))
        part = Part(new[:, :3], quads, new[:, 3:], None, part.layer, part.tint, part.piece)
    return part


def edges_of(faces):
    count = {}
    for f in faces:
        for a, b in zip(f, f[1:] + f[:1]):
            count.setdefault((min(a, b), max(a, b)), []).append((a, b))
    return count


def rim_of(part):
    return np.array([e for e, n in edges_of(part.faces).items() if len(n) == 1], int).reshape(-1, 2)


def average(at, edges):
    total, n = np.zeros_like(at), np.zeros(len(at))
    for a, b in (edges.T, edges.T[::-1]):
        np.add.at(total, a, at[b])
        np.add.at(n, a, 1)
    return np.where(n[:, None] > 0, total / np.maximum(n, 1)[:, None], at)


def even_rim(part, times=14):
    """Smooth the open edges, which follow the mesh in steps, into clean cuts."""
    count = edges_of(part.faces)
    rim, every = rim_of(part), np.array(list(count), int)
    on = np.zeros(len(part.at), bool)
    on[rim] = True
    for edges, move, rounds in ((rim, on, times), (every, ~on, 3)):
        for _ in range(rounds):
            part.at[move] = (part.at * .5 + average(part.at, edges) * .5)[move]
    return part


def soften(part, rounds, keep=None):
    """Pull a surface smooth. `keep` is 0..1 how much a vertex stays."""
    every = np.array(list(edges_of(part.faces)), int)
    k = 0 if keep is None else keep[:, None]
    first = part.at.copy()
    for _ in range(rounds):
        part.at = part.at * .5 + average(part.at, every) * .5
        part.at = part.at * (1 - k) + first * k
    return part


def hem(part, deep=0.010):
    """Turn the open edges in, so that cloth has thickness."""
    rim = [e[0] for e in edges_of(part.faces).values() if len(e) == 1]
    # A seam is open only on paper.
    spot = np.unique(np.round(part.at, 5), axis=0, return_inverse=True)[1].ravel()
    twice = [tuple(sorted((spot[a], spot[b]))) for a, b in rim]
    rim = [e for e, t in zip(rim, twice) if twice.count(t) == 1]
    if not rim:
        return part
    n = part.normals()
    vs = sorted({v for e in rim for v in e})
    new = {v: len(part.at) + i for i, v in enumerate(vs)}
    out = part.like(np.vstack([part.at, part.at[vs] - n[vs] * deep + [0, 0, 0.003]]),
                    part.faces + [(b, a, new[a], new[b]) for a, b in rim], np.append(np.arange(len(part.at)), vs))
    out.normal = None
    out.shade[len(part.at):] *= .55
    out.turned[len(part.at):] = 1
    return out


def wrap_uv(part, axis_x=0.0, shape=None):
    """Cloth uv in repeats, round the body or limb and down it, in real metres, taken from
    `shape`: the garment before it was hung."""
    at = part.at if shape is None else shape
    x, y, z = (at - [axis_x, 0, 0]).T
    mid = (y.min() + y.max()) / 2
    r = max(np.hypot(x, y - mid).mean(), 0.03)
    angle = np.arctan2(x, y - mid)
    size = FABRIC_M[part.layer] if part.layer < len(FABRIC_M) else .4
    uv = np.stack([angle * r, -z], 1) / size
    faces, extra, order, turn = [], {}, list(range(len(at))), 2 * math.pi * r / size
    uv = list(map(tuple, uv))
    for f in part.faces:
        us = [uv[v][0] for v in f]
        if max(us) - min(us) > turn / 2:
            g = []
            for v, u in zip(f, us):
                if u < 0:
                    if v not in extra:
                        extra[v] = len(order)
                        order.append(v)
                        uv.append((u + turn, uv[v][1]))
                    v = extra[v]
                g.append(v)
            f = tuple(g)
        faces.append(f)
    out = part.like(part.at[order], faces, order)
    out.uv = np.array(uv)
    return out


def lathe(rings, sides, bone, layer, tint, piece, wobble=0.0, seed=0):
    """A hat: (radius x, radius y, centre xyz) rings from the rim inwards and up."""
    rng = np.random.default_rng(seed)
    at, faces, phase = [], [], rng.uniform(0, 6.3, 3)
    for rx, ry, c in rings:
        for k in range(sides):
            a = 2 * math.pi * k / sides
            dip = wobble * rx * (math.sin(2 * a + phase[0]) + .6 * math.sin(3 * a + phase[1]) + .3 * math.sin(5 * a + phase[2]))
            at.append((c[0] + rx * math.cos(a), c[1] + ry * math.sin(a), c[2] + dip))
    for i in range(len(rings) - 1):
        for k in range(sides):
            a, b = i * sides + k, i * sides + (k + 1) % sides
            faces.append((a, b, b + sides, a + sides))
    w = np.zeros((len(at), len(BONES)))
    w[:, B[bone]] = 1
    return Part(at, faces, w, None, layer, tint, piece)


# ---------------------------------------------------------------- faces and hands that change shape

def pair(path, sides=False):
    names = [f"{path.split('/')[0]}/{s}{path.split('/')[1]}" for s in (("l-", "r-") if sides else ("",))]
    return names


# What may differ from face to face, then what a face does, then what a hand does. Each is a list of
# targets one way and a list the other way. figures/faces.rs has the same order.
SHAPES = [
    ("wide", ["head/head-scale-horiz-incr"], ["head/head-scale-horiz-decr"], .8),
    ("fat", ["head/head-fat-incr"], ["head/head-fat-decr"], .8),
    ("jaw", ["head/head-square", "chin/chin-width-incr"], ["head/head-invertedtriangular", "chin/chin-width-decr"], .7),
    ("chin_out", ["chin/chin-prominent-incr", "chin/chin-prognathism-incr"], ["chin/chin-prominent-decr", "chin/chin-prognathism-decr"], .7),
    ("chin_long", ["chin/chin-height-incr"], ["chin/chin-height-decr"], .8),
    ("nose_long", ["nose/nose-scale-depth-incr", "nose/nose-scale-vert-incr"], ["nose/nose-scale-depth-decr", "nose/nose-scale-vert-decr"], .7),
    ("nose_wide", ["nose/nose-width1-incr", "nose/nose-width2-incr", "nose/nose-width3-incr", "nose/nose-nostrils-width-incr"],
     ["nose/nose-width1-decr", "nose/nose-width2-decr", "nose/nose-width3-decr", "nose/nose-nostrils-width-decr"], .6),
    ("nose_hump", ["nose/nose-hump-incr", "nose/nose-curve-convex"], ["nose/nose-hump-decr", "nose/nose-curve-concave"], .7),
    ("nose_tip", ["nose/nose-point-up"], ["nose/nose-point-down"], .8),
    ("cheekbones", ["cheek/l-cheek-bones-incr", "cheek/r-cheek-bones-incr"], ["cheek/l-cheek-bones-decr", "cheek/r-cheek-bones-decr"], .8),
    ("cheeks", ["cheek/l-cheek-volume-incr", "cheek/r-cheek-volume-incr", "cheek/l-cheek-inner-incr", "cheek/r-cheek-inner-incr"],
     ["cheek/l-cheek-volume-decr", "cheek/r-cheek-volume-decr", "cheek/l-cheek-inner-decr", "cheek/r-cheek-inner-decr"], .7),
    ("eyes_big", ["eyes/l-eye-scale-incr", "eyes/r-eye-scale-incr"], ["eyes/l-eye-scale-decr", "eyes/r-eye-scale-decr"], .5),
    ("eyes_apart", ["eyes/l-eye-trans-out", "eyes/r-eye-trans-out"], ["eyes/l-eye-trans-in", "eyes/r-eye-trans-in"], .6),
    ("eyes_slant", ["eyes/l-eye-corner2-up", "eyes/r-eye-corner2-up"], ["eyes/l-eye-corner2-down", "eyes/r-eye-corner2-down"], .7),
    ("lids_heavy", ["eyes/l-eye-eyefold-down", "eyes/r-eye-eyefold-down", "eyes/l-eye-bag-incr", "eyes/r-eye-bag-incr"],
     ["eyes/l-eye-eyefold-up", "eyes/r-eye-eyefold-up", "eyes/l-eye-bag-decr", "eyes/r-eye-bag-decr"], .7),
    ("mouth_wide", ["mouth/mouth-scale-horiz-incr"], ["mouth/mouth-scale-horiz-decr"], .7),
    ("lips", ["mouth/mouth-upperlip-volume-incr", "mouth/mouth-lowerlip-volume-incr", "mouth/mouth-upperlip-height-incr", "mouth/mouth-lowerlip-height-incr"],
     ["mouth/mouth-upperlip-volume-decr", "mouth/mouth-lowerlip-volume-decr", "mouth/mouth-upperlip-height-decr", "mouth/mouth-lowerlip-height-decr"], .6),
    ("brow_low", ["eyebrows/eyebrows-trans-down", "forehead/forehead-nubian-incr"], ["eyebrows/eyebrows-trans-up", "forehead/forehead-nubian-decr"], .7),
    ("ears_out", ["ears/l-ear-wing-incr", "ears/r-ear-wing-incr", "ears/l-ear-scale-incr", "ears/r-ear-scale-incr"],
     ["ears/l-ear-wing-decr", "ears/r-ear-wing-decr", "ears/l-ear-scale-decr", "ears/r-ear-scale-decr"], .6),
    ("aged", ["head/head-age-incr", "neck/neck-double-incr", "mouth/mouth-angles-down"], ["head/head-age-decr"], .8),
    ("blink", ["expression/units/caucasian/eye-left-closure", "expression/units/caucasian/eye-right-closure"], None, 1.0),
    ("smile", ["expression/units/caucasian/mouth-corner-puller", "expression/units/caucasian/mouth-retraction"], None, .5),
    ("speak", ["expression/units/caucasian/mouth-open"], None, .55),
    ("brows_up", ["expression/units/caucasian/eyebrows-left-up", "expression/units/caucasian/eyebrows-right-up"],
     ["expression/units/caucasian/eyebrows-left-down", "expression/units/caucasian/eyebrows-right-down"], 1.0),
    ("squint", ["expression/units/caucasian/eye-left-slit", "expression/units/caucasian/eye-right-slit"], None, .7),
]
HAND_SHAPES = ["grip", "open"]


def target(folder, name, count):
    out = np.zeros((count, 3))
    with gzip.open(folder / f"{name}.target.gz", "rt") as lines:
        for line in lines:
            f = line.split()
            if len(f) == 4 and not f[0].startswith("#"):
                x, y, z = (float(v) for v in f[1:])
                out[int(f[0])] = (x * .1, -z * .1, y * .1)
    return out


def shapes(body):
    """Which vertices change, and by how much: heads and eyes by SHAPES, hands by HAND_SHAPES."""
    folder = Path(body.work) / "user/extensions/user_default/mpfb/data/targets"
    n = len(body.at)
    delta = []
    for _, plus, minus, gain in SHAPES:
        d = sum(target(folder, p, n) for p in plus)
        if minus:
            d = (d - sum(target(folder, m, n) for m in minus)) / 2
        delta.append(d * gain)
    delta = np.array(delta)
    shows = body.groups["body"] | body.groups["helper-l-eye"] | body.groups["helper-r-eye"] | body.groups["helper-upper-teeth"]
    head = shows & (np.isin(body.main, [B["head"], B["neck_01"]]) | (np.abs(delta).max((0, 2)) > 1e-4)) & (body.at[:, 2] > body.joint[B["spine_03"]][2])
    hand = body.groups["body"] & body.is_in("hand") & ~head
    t = np.array([(f[0], f[i], f[i + 1]) for f in body.faces for i in range(1, len(f) - 1)])
    rest = normals(body.at, t)
    # Deltas were made for the pose with the arms out; head and neck do not turn between the two.
    rows = []
    for pick, moves in ((head, delta), (hand, np.array([body.grip, body.open]))):
        for m in moves:
            m[~pick] = 0
        rows.append((np.nonzero(pick)[0], moves[:, pick], np.array([(normals(body.at + m, t) - rest)[pick] for m in moves])))
    return rows
