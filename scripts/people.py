#!/usr/bin/env python3
"""Make the residents: bodies, clothes of about 1750, levels of detail and motions.

    VENV_PYTHON scripts/people.py KTX_BINARY WORK_DIR [preview] [PEOPLE...]

Needs a Python with `bpy` 5 (Blender as a module), numpy and Pillow, plus curl and
`ktx` 4.3. The game needs none of it: the files written to
crates/kepler-view/assets/people are committed.

Bodies, skins, hair and boots are MakeHuman assets, CC0 (static.makehumancommunity.org),
fitted by its Blender add-on MPFB, which is a tool here and not shipped. Fabrics are
Poly Haven scans, CC0. The clothes are cut from MakeHuman's helper surfaces by this
script. Only what shows is kept: skin under clothes is removed from every figure.

figures.bin, little endian: magic "KFIG", u32 figures, u32 levels, u32 bones, u32 clips,
u32 frames; then per figure and level: u32 vertices, u32 indices, the vertices (see
VERTEX) and u32 indices; then the same for each prop. Bones pose vertices by rows of
motions.bin: f16 [figure][clip][frame][bone][3][4], the upper three rows of a matrix;
the last bone is the prop's.
Units are metres; x is the figure's right, y up, and it faces -z.
"""
import json, math, os, struct, subprocess, sys, zipfile
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "crates/kepler-view/assets/people"
PACKS = "https://files.makehumancommunity.org/asset_packs/{0}/{0}_cc0.zip"
MPFB = ("https://extensions.blender.org/download/sha256:c075b3e9b94b8e5556a5f03f4653602d02ea306de081"
        "26e8f55ed6dee28a2dad/add-on-mpfb-v2.0.18.zip")
LEVELS = [9000, 2200, 450]
FRAMES = 32
VERTEX = np.dtype([("at", "<f4", 3), ("normal", "<f4", 3), ("uv", "<f4", 2),
                   ("look", "u1", 4), ("bones", "u1", 4), ("weights", "u1", 4)])

# Texture layers: fabrics, then hair and beards (with alpha), then one page of skin per figure.
# The fourth is straw for hats in the valley and fur elsewhere.
FABRICS = ["rough_linen", "caban", "brown_leather"]
FOURTH = {"valley": "thatch_roof_angled"}
FURRY = "curly_teddy_natural"
LINEN, WOOL, LEATHER, STRAW = range(4)
FUR = STRAW
FABRIC_M = [0.35, 0.45, 0.5, 0.45]
# What a person's own colours tint; see figures.rs.
AS_IS, COAT, LOWER, WHITE, BOOTS, HAIR, HAT = range(7)

BONES = ["pelvis", "spine_01", "spine_02", "spine_03", "neck_01", "head",
         "clavicle_l", "upperarm_l", "lowerarm_l", "hand_l", "clavicle_r", "upperarm_r", "lowerarm_r", "hand_r",
         "thigh_l", "calf_l", "foot_l", "ball_l", "thigh_r", "calf_r", "foot_r", "ball_r"]
PARENT = [-1, 0, 1, 2, 3, 4, 3, 6, 7, 8, 3, 10, 11, 12, 0, 14, 15, 16, 0, 18, 19, 20]
B = {n: i for i, n in enumerate(BONES)}
CLIPS = ["stand", "talk", "walk", "run", "hoe", "chop", "hammer", "sit", "play", "weak"]

SYS = "makehuman_system_assets/"
SKIN = SYS + "skins/{0}/{0}.mhmat"
HAIRS = {n: SYS + f"hair/{n}/{n}.mhclo" for n in ["short01", "short02", "short04", "bob02", "braid01"]}
# Every people packs the same five, so that the layers of skin start at the same number.
HAIR_LAYERS = ["bob02", "braid01", "bun", "short01", "short02"]
HAIRS["bun"] = "hair01/hair/rehmanpolanski_hair_bun_brown/rehmanpolanski_hair_bun_brown.mhclo"
BEARD = "bodyparts05/clothes/grinsegold_beard_sigmund_wip/grinsegold_beard_sigmund_wip.mhclo"
BROWS = SYS + "eyebrows/eyebrow001/eyebrow001.mhclo"
BOOT = "shoes01/clothes/toigo_ankle_boots_{0}/toigo_ankle_boots_{0}.mhclo"

# Every people has its own bodies, faces and clothes, shaped by where it lives, and its own
# folder of assets. Another land's people is another entry here, with its own cuts in `dress`.
# race; then per figure:
# name, sex (1 = man), age, height, weight, muscle, skin, hair, beard, clothes
PEOPLES = {
    "valley": ({"caucasian": 1.0, "asian": 0.0, "african": 0.0}, [
        ("farmer", 1, .50, .50, .45, .60, "middleage_caucasian_male", "short02", False, "coat straw"),
        ("woodcutter", 1, .55, .50, .55, .70, "middleage_caucasian_male", "short01", True, "shirt felt"),
        ("crafter", 1, .45, .45, .50, .60, "young_caucasian_male", "short02", False, "shirt apron"),
        ("farmwife", 0, .50, .50, .50, .50, "middleage_caucasian_female", "bun", False, "gown apron cap"),
        ("maid", 0, .40, .55, .45, .50, "young_caucasian_female", "braid01", False, "gown apron"),
        ("weaver", 0, .55, .45, .60, .45, "middleage_caucasian_female", "bun", False, "gown shawl cap"),
        ("grandfather", 1, .90, .45, .45, .35, "old_caucasian_male", "short02", True, "coat felt"),
        ("grandmother", 0, .90, .40, .55, .35, "old_caucasian_female", "bun", False, "gown shawl cap"),
        ("boy", 1, .19, .50, .45, .50, "young_caucasian_male", "short01", False, "shirt"),
        ("girl", 0, .19, .50, .45, .50, "young_caucasian_female", "bob02", False, "gown apron"),
    ]),
    # An oasis at the edge of the Sahara: long loose robes, heads wrapped against sun and sand.
    "desert": ({"caucasian": .5, "asian": 0.0, "african": .5}, [
        ("farmer", 1, .50, .50, .40, .60, "middleage_african_male", "short01", True, "robe short sash turban"),
        ("woodcutter", 1, .52, .52, .45, .65, "middleage_caucasian_male*.74,.62,.50", "short01", True, "robe short sash turban"),
        ("crafter", 1, .42, .48, .42, .55, "young_african_male", "short01", False, "robe sash turban"),
        ("farmwife", 0, .50, .50, .48, .50, "middleage_african_female", "bun", False, "robe sash veil"),
        ("maid", 0, .38, .52, .42, .50, "young_caucasian_female*.76,.64,.52", "bun", False, "robe sash veil"),
        ("weaver", 0, .55, .46, .55, .45, "middleage_caucasian_female*.74,.62,.50", "bun", False, "robe shawl veil"),
        ("grandfather", 1, .90, .46, .40, .35, "old_african_male", "short01", True, "robe shawl turban"),
        ("grandmother", 0, .90, .40, .50, .35, "old_caucasian_female*.74,.63,.52", "bun", False, "robe shawl veil"),
        ("boy", 1, .19, .50, .42, .50, "young_african_male", "short01", False, "robe short"),
        ("girl", 0, .19, .50, .42, .50, "young_caucasian_female*.76,.64,.52", "braid01", False, "robe sash"),
    ]),
    # A clearing in the northern forest: white linen with woven bands, sheepskin, fur.
    "woods": ({"caucasian": 1.0, "asian": 0.0, "african": 0.0}, [
        ("farmer", 1, .50, .52, .48, .62, "middleage_caucasian_male", "short02", True, "tunic linen belt band felt"),
        ("woodcutter", 1, .52, .54, .55, .72, "middleage_caucasian_male", "short01", True, "tunic linen belt band fleece furhat"),
        ("crafter", 1, .43, .48, .50, .60, "young_caucasian_male", "short02", False, "tunic linen belt band apron"),
        ("farmwife", 0, .50, .50, .52, .50, "middleage_caucasian_female", "bun", False, "pinafore band apron kerchief"),
        ("maid", 0, .40, .54, .45, .50, "young_caucasian_female", "braid01", False, "pinafore band"),
        ("weaver", 0, .55, .46, .58, .45, "middleage_caucasian_female", "bun", False, "pinafore band shawl kerchief"),
        ("grandfather", 1, .90, .46, .46, .35, "old_caucasian_male", "short02", True, "tunic linen belt band fleece furhat"),
        ("grandmother", 0, .90, .40, .55, .35, "old_caucasian_female", "bun", False, "pinafore band shawl kerchief"),
        ("boy", 1, .19, .50, .45, .50, "young_caucasian_male", "short02", False, "tunic linen belt band"),
        ("girl", 0, .19, .50, .45, .50, "young_caucasian_female", "braid01", False, "pinafore band"),
    ]),
    # Herders and fishers below bare fells: thick belted wool, bright bands, fur about the head.
    "snow": ({"caucasian": .75, "asian": .25, "african": 0.0}, [
        ("farmer", 1, .50, .44, .52, .62, "middleage_caucasian_male*.95,.90,.86", "short02", True, "tunic belt band furcap"),
        ("woodcutter", 1, .54, .46, .55, .68, "middleage_caucasian_male*.92,.87,.83", "short01", True, "tunic belt band fleece furcap"),
        ("crafter", 1, .43, .44, .50, .60, "young_caucasian_male*.96,.91,.86", "short02", False, "tunic belt band furcap"),
        ("farmwife", 0, .50, .44, .55, .50, "middleage_caucasian_female*.96,.91,.86", "bun", False, "tunic long belt band kerchief"),
        ("maid", 0, .40, .48, .48, .50, "young_caucasian_female*.97,.92,.88", "braid01", False, "tunic long belt band furcap"),
        ("weaver", 0, .55, .42, .60, .45, "middleage_caucasian_female*.95,.90,.85", "bun", False, "tunic long belt band shawl kerchief"),
        ("grandfather", 1, .90, .42, .48, .35, "old_caucasian_male*.95,.90,.86", "short02", True, "tunic belt band shawl furcap"),
        ("grandmother", 0, .90, .38, .55, .35, "old_caucasian_female*.95,.90,.86", "bun", False, "tunic long belt band shawl kerchief"),
        ("boy", 1, .19, .48, .50, .50, "young_caucasian_male*.97,.92,.88", "short01", False, "tunic belt band furcap"),
        ("girl", 0, .19, .48, .50, .50, "young_caucasian_female*.97,.92,.88", "braid01", False, "tunic long belt band"),
    ]),
}


def curl(url, to):
    if not Path(to).exists():
        subprocess.run(["curl", "-sfL", "--retry", "4", "-A", "asset-fetch/1.0", "-o", str(to), url], check=True)


def fetch(work):
    (work / "dl").mkdir(parents=True, exist_ok=True)
    for pack in ["makehuman_system_assets", "hair01", "shoes01", "bodyparts05"]:
        curl(PACKS.format(pack), work / f"dl/{pack}.zip")
        if not (work / f"packs/{pack}").exists():
            zipfile.ZipFile(work / f"dl/{pack}.zip").extractall(work / f"packs/{pack}")
    addon = work / "user/extensions/user_default/mpfb"
    curl(MPFB, work / "dl/mpfb.zip")
    if not addon.exists():
        zipfile.ZipFile(work / "dl/mpfb.zip").extractall(addon)
    for name in [*FABRICS, *FOURTH.values(), FURRY]:
        api = work / f"dl/{name}.json"
        curl(f"https://api.polyhaven.com/files/{name}", api)
        files = json.loads(api.read_text())
        for key in ["Diffuse", "nor_gl"]:
            curl(files[key]["1k"]["png"]["url"], work / f"dl/{name}_{key}.png")


# ---------------------------------------------------------------- bodies

def start_blender(work):
    os.environ["BLENDER_USER_RESOURCES"] = str(work / "user")
    import bpy
    import addon_utils
    bpy.ops.wm.read_factory_settings(use_empty=True)
    addon_utils.modules_refresh()
    addon_utils.enable("bl_ext.user_default.mpfb", default_set=True)


class Part:
    """Triangles with everything a vertex carries, in MakeHuman's axes: z up, facing -y."""

    def __init__(self, at, faces, weights, uv=None, layer=0, tint=AS_IS):
        self.at, self.faces, self.weights = np.asarray(at, float), faces, weights
        self.uv = np.zeros((len(at), 2)) if uv is None else uv
        self.layer, self.tint = layer, tint
        self.shade = np.ones(len(at))

    def triangles(self):
        return np.array([(f[0], f[i], f[i + 1]) for f in self.faces for i in range(1, len(f) - 1)], int).reshape(-1, 3)

    def normals(self):
        t = self.triangles()
        n = np.cross(self.at[t[:, 1]] - self.at[t[:, 0]], self.at[t[:, 2]] - self.at[t[:, 0]])
        out = np.zeros_like(self.at)
        for k in range(3):
            np.add.at(out, t[:, k], n)
        # Vertices that share a place share a normal, or seams would open.
        key = np.round(self.at * 20000).astype(int)
        _, same = np.unique(key, axis=0, return_inverse=True)
        total = np.zeros((same.max() + 1, 3))
        np.add.at(total, same.ravel(), out)
        out = total[same.ravel()]
        return out / np.maximum(np.linalg.norm(out, axis=1, keepdims=True), 1e-12)

    def keep(self, faces):
        """Only these faces, and only the vertices they use."""
        used = np.unique([v for f in faces for v in f]).astype(int)
        new = {o: i for i, o in enumerate(used)}
        part = Part(self.at[used], [tuple(new[v] for v in f) for f in faces], self.weights[used], self.uv[used],
                    self.layer, self.tint)
        part.shade = self.shade[used]
        return part


def bone_weights(ob):
    """Weights on our bones; fingers count as the hand."""
    to = {}
    for g in ob.vertex_groups:
        if g.name in B:
            to[g.index] = B[g.name]
        elif g.name.split("_")[0] in ("index", "middle", "ring", "pinky", "thumb") and g.name[-2:] in ("_l", "_r"):
            to[g.index] = B["hand" + g.name[-2:]]
        elif g.name == "Root":
            to[g.index] = 0
    w = np.zeros((len(ob.data.vertices), len(BONES)))
    for v in ob.data.vertices:
        for g in v.groups:
            if g.group in to:
                w[v.index, to[g.group]] += g.weight
    none = w.sum(1) < 1e-6
    w[none, B["head"]] = 1
    return w / w.sum(1, keepdims=True)


def part_of(ob, pick=None, layer=0, tint=AS_IS):
    """An object's mesh split at its uv seams."""
    me = ob.data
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
    return Part(at[order], faces, weights[order], np.array(uv), layer, tint)


class Body:
    def __init__(self, work, spec, race):
        import bpy
        from bl_ext.user_default.mpfb.services.humanservice import HumanService
        from bl_ext.user_default.mpfb.services.targetservice import TargetService
        name, sex, age, height, weight, muscle, *_ = spec
        for ob in list(bpy.data.objects):
            bpy.data.objects.remove(ob)
        macro = TargetService.get_default_macro_info_dict()
        macro.update(gender=float(sex), age=age, height=height, weight=weight, muscle=muscle, cupsize=.45, firmness=.5)
        macro["race"] = dict(race)
        self.ob = HumanService.create_human(mask_helpers=False, macro_detail_dict=macro, scale=0.1)
        TargetService.bake_targets(self.ob)
        rig = HumanService.add_builtin_rig(self.ob, "game_engine")
        self.joint = np.array([rig.matrix_world @ rig.data.bones[b].head_local for b in BONES])
        self.crown = np.array(rig.matrix_world @ rig.data.bones["head"].tail_local)
        self.tip = {s: np.array(rig.matrix_world @ rig.data.bones["middle_01_" + s].tail_local) for s in "lr"}
        self.service, self.work = HumanService, work
        groups = {g.index: g.name for g in self.ob.vertex_groups}
        self.curl(rig, groups)
        self.groups = {}
        for v in self.ob.data.vertices:
            for g in v.groups:
                self.groups.setdefault(groups[g.group], np.zeros(len(self.ob.data.vertices), bool))[v.index] = True
        self.at = np.array([self.ob.matrix_world @ v.co for v in self.ob.data.vertices])
        self.weights = bone_weights(self.ob)

    def curl(self, rig, groups):
        """Bend the spread fingers into a loose fist that rests and holds a shaft."""
        verts = self.ob.data.vertices
        at = np.array([v.co for v in verts])
        move = np.zeros_like(at)
        place = lambda b, end="head_local": np.array(getattr(rig.data.bones[b], end))
        for s in "lr":
            side = place(f"index_01_{s}") - place(f"pinky_01_{s}")
            side /= np.linalg.norm(side)
            for finger in ("index", "middle", "ring", "pinky"):
                R, T = np.eye(3), np.zeros(3)
                for n, angle in ((1, .55), (2, .80), (3, .50)):
                    name = f"{finger}_0{n}_{s}"
                    joint, along = place(name), place(name, "tail_local") - place(name)
                    # Towards the palm, which faces the body.
                    inward = np.cross(side, along)[0] * joint[0] < 0
                    turn = rot(side, angle if inward else -angle)
                    T = T + R @ (joint - turn @ joint)
                    R = R @ turn
                    index = [i for i, g in groups.items() if g == name][0]
                    for v in verts:
                        for g in v.groups:
                            if g.group == index:
                                move[v.index] += g.weight * (R @ at[v.index] + T - at[v.index])
        verts.foreach_set("co", (at + move).ravel())
        self.ob.data.update()

    def add(self, asset, kind, layer, tint):
        ob = self.service.add_mhclo_asset(str(self.work / "packs" / asset), self.ob, asset_type=kind, subdiv_levels=0,
                                          material_type="GAMEENGINE")
        part = part_of(ob, layer=layer, tint=tint)
        # Image rows run downwards.
        part.uv = part.uv * [1, -1] + [0, 1]
        return part

    def helper(self, group, pick):
        """A piece of a helper surface: quads whose vertices satisfy `pick`, welded."""
        inside = self.groups[group] & pick
        faces = [tuple(p.vertices) for p in self.ob.data.polygons if all(inside[v] for v in p.vertices)]
        return Part(self.at, faces, self.weights).keep(faces)


# ---------------------------------------------------------------- clothes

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
        points, rim = [], np.zeros((len(at), both.shape[1])),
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
        part = Part(new[:, :3], quads, new[:, 3:], None, part.layer, part.tint)
    return part


def wrap_uv(part, axis_x=0.0):
    """Cloth uv in repeats: round the body or limb and down it, in real metres."""
    x, y, z = (part.at - [axis_x, 0, 0]).T
    r = max(np.hypot(x, y - y.mean()).mean(), 0.03)
    angle = np.arctan2(x, y - y.mean())
    part.uv = np.stack([angle * r, z], 1) / FABRIC_M[part.layer]
    # Cut the wrap where the angle jumps.
    faces, extra = [], {}
    uv, order = list(map(tuple, part.uv)), list(range(len(part.at)))
    turn = 2 * math.pi * r / FABRIC_M[part.layer]
    for f in part.faces:
        us = [part.uv[v][0] for v in f]
        if max(us) - min(us) > turn / 2:
            g = []
            for v, u in zip(f, us):
                if u < 0:
                    if v not in extra:
                        extra[v] = len(order)
                        order.append(v)
                        uv.append((u + turn, part.uv[v][1]))
                    v = extra[v]
                g.append(v)
            f = tuple(g)
        faces.append(f)
    out = Part(part.at[order], faces, part.weights[order], np.array(uv), part.layer, part.tint)
    out.shade = part.shade[order]
    return out


def even_rim(part, times=14):
    """Smooth the open edges, which follow the mesh in steps, into clean cuts."""
    count = {}
    for f in part.faces:
        for a, b in zip(f, f[1:] + f[:1]):
            count[min(a, b), max(a, b)] = count.get((min(a, b), max(a, b)), 0) + 1
    rim = np.array([e for e, n in count.items() if n == 1], int).reshape(-1, 2)
    every = np.array(list(count), int)
    on = np.zeros(len(part.at), bool)
    on[rim] = True
    # Edges move along the rim; the cloth next to them follows a little.
    for edges, move, rounds in ((rim, on, times), (every, ~on, 3)):
        for _ in range(rounds):
            total, n = np.zeros_like(part.at), np.zeros(len(part.at))
            for a, b in (edges.T, edges.T[::-1]):
                np.add.at(total, a, part.at[b])
                np.add.at(n, a, 1)
            ok = move & (n > 0)
            part.at[ok] = part.at[ok] * .5 + total[ok] / n[ok, None] * .5
    return part


def buttons(part, k, low, high, every, layer, tint):
    """A row of buttons down the front of a garment."""
    front = part.at[(np.abs(part.at[:, 0]) < .03 * k)]
    pieces = []
    for z in np.arange(high, low, -every):
        near = front[np.abs(front[:, 2] - z) < .02 * k]
        if not len(near):
            continue
        c = np.array([.012 * k, near[:, 1].min() - .001, z])
        ring = [c + [.009 * k * math.cos(a), .002, .009 * k * math.sin(a)] for a in np.arange(8) * math.pi / 4]
        i = np.argmin(((part.at - c) ** 2).sum(1))
        w = np.repeat(part.weights[i:i + 1], 9, 0)
        fan = [(8, b, (b + 1) % 8) for b in range(8)]
        pieces.append(Part(np.array(ring + [c - [0, .004 * k, 0]]), fan, w, np.zeros((9, 2)), layer, tint))
    return pieces


def cloth(part, layer, tint, off, loose=0.004, size=0.09, seed=1, times=1):
    """Turn a surface near the body into a garment `off` metres away from it, creased."""
    part = even_rim(refine(part, times))
    # Broad folds, and finer creases that run across them.
    creases = smooth_noise(part.at * [1, 1, .55], size, seed)
    fine = 1 - 2 * np.abs(smooth_noise(part.at * [1, 1, 1.6], size * .8, seed + 50))
    creases = .75 * creases + .5 * fine
    part.at = part.at + part.normals() * (off + loose * creases)[:, None]
    part.layer, part.tint = layer, tint
    part.shade = np.clip(0.84 + 0.2 * creases, 0.5, 1)
    return part


def hem(part, deep=0.012):
    """Turn the open edges in, so that cloth has thickness."""
    count = {}
    for f in part.faces:
        for a, b in zip(f, f[1:] + f[:1]):
            count.setdefault((min(a, b), max(a, b)), []).append((a, b))
    rim = [e[0] for e in count.values() if len(e) == 1]
    if not rim:
        return part
    n = part.normals()
    vs = sorted({v for e in rim for v in e})
    new = {v: len(part.at) + i for i, v in enumerate(vs)}
    part.at = np.vstack([part.at, part.at[vs] - n[vs] * deep + [0, 0, 0.004]])
    part.weights = np.vstack([part.weights, part.weights[vs]])
    part.uv = np.vstack([part.uv, part.uv[vs]])
    part.shade = np.append(part.shade, part.shade[vs] * 0.7)
    part.faces = part.faces + [(b, a, new[a], new[b]) for a, b in rim]
    return part


def pleat(part, top, bottom, folds, deep, flare, seed):
    """Folds that deepen towards the hem of a skirt or coat tail."""
    c = part.at[:, 1].mean()
    x, y, z = part.at.T
    t = np.clip((top - z) / (top - bottom), 0, 1)
    angle = np.arctan2(x, y - c)
    wave = np.sin(angle * folds + 1.3 * np.sin(angle * 3 + seed)) + .4 * np.sin(angle * folds * 2.3 + seed)
    out = np.stack([x, y - c, np.zeros_like(x)], 1)
    out /= np.maximum(np.linalg.norm(out, axis=1, keepdims=True), 1e-6)
    part.at = part.at + out * (t * flare + t ** 0.8 * deep * wave)[:, None]
    part.shade = np.clip(part.shade * (1 - .33 * t ** .5 * np.clip(-wave, 0, 1)), 0, 1)
    return part


def lathe(rings, sides, bone, layer, tint, wobble=0.0, seed=0):
    """A hat: (radius x, radius y, centre xyz) rings from the rim inwards and up."""
    rng = np.random.default_rng(seed)
    at, faces = [], []
    phase = rng.uniform(0, 6.3, 3)
    for rx, ry, c in rings:
        for k in range(sides):
            a = 2 * math.pi * k / sides
            dip = wobble * rx * (math.sin(2 * a + phase[0]) + .6 * math.sin(3 * a + phase[1]))
            at.append((c[0] + rx * math.cos(a), c[1] + ry * math.sin(a), c[2] + dip))
    for i in range(len(rings) - 1):
        for k in range(sides):
            a, b = i * sides + k, i * sides + (k + 1) % sides
            faces.append((a, b, b + sides, a + sides))
    w = np.zeros((len(at), len(BONES)))
    w[:, B[bone]] = 1
    return Part(at, faces, w, None, layer, tint)


def soften(part, rounds):
    """Pull a surface smooth, so that a cloth laid over ears and chin hangs instead of clinging."""
    edges = np.array(sorted({(min(a, b), max(a, b)) for f in part.faces for a, b in zip(f, f[1:] + f[:1])}), int)
    for _ in range(rounds):
        total, n = np.zeros_like(part.at), np.zeros(len(part.at))
        for a, b in (edges.T, edges.T[::-1]):
            np.add.at(total, a, part.at[b])
            np.add.at(n, a, 1)
        part.at = part.at * .5 + total / np.maximum(n, 1)[:, None] * .5
    return part


def wide_sleeves(part, body, wide):
    """Open the sleeves towards the wrist, away from the bones of the forearm."""
    main = part.weights.argmax(1)
    for s in "lr":
        a, b = body.joint[B["lowerarm_" + s]], body.joint[B["hand_" + s]]
        on = np.isin(main, [B["lowerarm_" + s], B["hand_" + s]])
        t = np.clip((part.at - a) @ (b - a) / ((b - a) @ (b - a)), 0, 1)
        away = part.at - (a + t[:, None] * (b - a))
        away /= np.maximum(np.linalg.norm(away, axis=1, keepdims=True), 1e-6)
        # Loose cloth hangs: more below the arm than above it.
        hang = 1 + .8 * np.clip(-away[:, 2], 0, 1)
        part.at = part.at + away * (on * wide * t * hang)[:, None]
    return part


def band_of(part, low, high, layer, tint, off=.004):
    """A woven band sewn on a finished garment between two heights."""
    faces = [f for f in part.faces if all(low <= part.at[v][2] <= high for v in f)]
    if not faces:
        return None
    band = Part(part.at + part.normals() * off, faces, part.weights, part.uv, layer, tint)
    band.shade = part.shade
    return band.keep(faces)


def round_about(under, middle, heights, off, layer, tint, sides=48, gap=None, seed=1, loose=.004, fall=0.0):
    """Cloth laid round what is already worn: at every height and direction as far out as that, and
    `off` more. `middle(z)` is the axis; `gap(z)` leaves out that half angle in front, for a face."""
    at = np.vstack([p.at for p in under])
    weights = np.vstack([p.weights for p in under])
    # Never round the arms as well.
    arm = [B[b + s] for b in ("upperarm", "lowerarm", "hand") for s in ("_l", "_r")]
    free = weights[:, arm].sum(1) < .3
    at, weights = at[free], weights[free]
    step = abs(heights[0] - heights[-1]) / max(len(heights) - 1, 1)
    angles = np.arange(sides) * 2 * math.pi / sides
    far = np.zeros((len(heights), sides))
    for i, z in enumerate(heights):
        near = np.abs(at[:, 2] - z) < max(step, .012)
        d = at[near][:, :2] - middle(z)
        a, reach = np.arctan2(d[:, 0], -d[:, 1]), np.hypot(*d.T)
        for j, b in enumerate(angles):
            apart = np.abs((a - b + math.pi) % (2 * math.pi) - math.pi)
            hit = reach[apart < .16]
            far[i, j] = hit.max() if len(hit) else 0
        far[i][far[i] == 0] = far[i][far[i] > 0].mean() if (far[i] > 0).any() else 0
    # Cloth spans hollows, and hangs from what is wider above it.
    for i in range(1, len(heights)):
        far[i] = np.maximum(far[i], far[i - 1] * fall)
    for _ in range(3):
        far = np.maximum(far, (np.roll(far, 1, 1) + np.roll(far, -1, 1)) / 2)
    points, inside = [], []
    for i, z in enumerate(heights):
        for j, b in enumerate(angles):
            r = far[i, j] + off
            points.append((*(middle(z) + r * np.array([math.sin(b), -math.cos(b)])), z))
            turn = min(b, 2 * math.pi - b)
            inside.append(gap is not None and turn < gap(z))
    points = np.array(points)
    faces = []
    for i in range(len(heights) - 1):
        for j in range(sides):
            f = (i * sides + j, (i + 1) * sides + j, (i + 1) * sides + (j + 1) % sides, i * sides + (j + 1) % sides)
            if not any(inside[v] for v in f):
                faces.append(f)
    near = [np.argmin(((at - p) ** 2).sum(1)) for p in points]
    part = Part(points, faces, weights[near]).keep(faces)
    n = part.normals()
    out = part.at - np.array([[*middle(z), z] for z in part.at[:, 2]])
    if (n * out).sum() < 0:
        part.faces = [f[::-1] for f in part.faces]
    return cloth(part, layer, tint, 0, loose, .06, seed, 1)


def wound(mid, rx, ry, low, k, layer, tint, seed):
    """A turban: a long cloth wound about the head in slanting turns."""
    sides, rows = 44, 15
    rng = np.random.default_rng(seed)
    lean, turns = rng.uniform(.010, .022) * k, rng.uniform(3.2, 4.2)
    at, shade = [], []
    for i in range(rows):
        t = i / (rows - 1)
        # A thick ring that closes over the crown.
        bulge = 1.12 + .46 * math.sin(math.pi * min(t * 1.25 + .06, 1)) if t < .72 else 1.34 * math.cos((t - .72) / .28 * math.pi / 2) + .02
        for j in range(sides):
            a = 2 * math.pi * j / sides
            fold = math.sin(2 * math.pi * turns * t + 1.6 * math.sin(a + seed) + .5 * math.sin(2 * a))
            r = bulge * (1 + .035 * fold * (t < .9))
            at.append((mid[0] + rx * r * math.cos(a), mid[1] + ry * r * math.sin(a),
                       low - .016 * k + .142 * k * t ** .9 + lean * math.sin(a + 1.2 * seed)))
            shade.append(np.clip(.82 + .24 * fold, .5, 1))
    faces = [(i * sides + j, i * sides + (j + 1) % sides, (i + 1) * sides + (j + 1) % sides, (i + 1) * sides + j)
             for i in range(rows - 1) for j in range(sides)]
    w = np.zeros((len(at), len(BONES)))
    w[:, B["head"]] = 1
    out = Part(at, faces, w, None, layer, tint)
    out.shade = np.array(shade)
    return out


def dress(body, spec):
    name, sex, *_, clothes = spec
    clothes = clothes.split()
    j = {b: body.joint[i] for b, i in B.items()}
    seed = sum(map(ord, name))
    main = body.weights.argmax(1)
    x, y, z = body.at.T
    is_in = lambda *bones: np.isin(main, [B[b + s] for b in bones for s in ("", "_l", "_r") if b + s in B])
    trunk = is_in("pelvis", "spine_01", "spine_02", "spine_03", "clavicle")
    tall = body.crown[2]
    hip, knee, ankle = (j[b][2] for b in ("thigh_l", "calf_l", "foot_l"))
    waist, neck = j["spine_02"][2], j["neck_01"][2]
    # Along the forearm, 0 at the elbow and 1 at the wrist.
    fore = np.zeros(len(body.at))
    for s in "lr":
        a, b = j["lowerarm_" + s], j["hand_" + s]
        side = np.sign(a[0]) == np.sign(x)
        fore = np.where(side, (body.at - a) @ (b - a) / ((b - a) @ (b - a)), fore)
    k = tall / 1.75
    parts = []
    add = lambda part, axis=0.0: parts.append(wrap_uv(hem(part), axis))

    sleeve_end = 0.55 if "shirt" in clothes else 0.92
    arms = is_in("upperarm") | (is_in("lowerarm") & (fore < sleeve_end))
    top = (trunk | arms) & (z < neck + 0.01 * k)
    whole = {"robe", "tunic", "pinafore"} & set(clothes)
    if whole:
        long_dress(body, clothes, sex, k, seed, add, dict(is_in=is_in, trunk=trunk, top=top, arms=arms, hip=hip, knee=knee,
                                                          ankle=ankle, waist=waist, neck=neck, j=j))
    elif sex:
        stout = "coat" in clothes
        for s, sign in (("l", 1), ("r", -1)):
            leg = is_in("thigh") & (np.sign(x) == np.sign(j["thigh_" + s][0]))
            calf = is_in("calf") & (np.sign(x) == np.sign(j["thigh_" + s][0]))
            breeches = body.helper("helper-tights", (leg | (calf & (z > knee - .06 * k)) | (is_in("pelvis") & (z < waist)))
                                   & (np.sign(x + sign * 1e-4) * np.sign(j["thigh_" + s][0]) >= 0))
            add(cloth(breeches, WOOL, LOWER, .014 * k, .006, .10, seed + sign), j["thigh_" + s][0])
            hose = body.helper("helper-tights", calf & (z < knee + .01 * k) & (z > ankle - .02 * k))
            add(cloth(hose, LINEN, WHITE, .004, .001, .05, seed), j["calf_" + s][0])
        front = lambda p, low: parts.extend(buttons(p, k, low, neck - .09 * k, .055 * k, LEATHER, BOOTS))
        shirt = body.helper("helper-tights", top & (z > hip - .02 * k))
        shirt = cloth(shirt, WOOL if stout else LINEN, COAT if stout else WHITE, .020 * k if stout else .014 * k, .007, .11, seed)
        if stout:
            front(shirt, waist - .05 * k)
        add(shirt)
        if stout:
            tail = body.helper("helper-skirt", (z < waist + .06 * k) & (z > knee - .02 * k))
            tail = cloth(tail, WOOL, COAT, .024 * k, .004, .15, seed)
            add(pleat(tail, waist, knee, 9, .014 * k, .03 * k, seed))
        else:
            vest = body.helper("helper-tights", trunk & (z > hip + .02 * k) & (z < neck - .03 * k) & (np.abs(x) < .155 * k))
            vest = cloth(vest, WOOL, COAT, .024 * k, .004, .12, seed + 4)
            if "apron" not in clothes:
                front(vest, hip + .06 * k)
            add(vest)
        scarf_z = neck - .02 * k
        scarf = body.helper("helper-tights", (trunk | is_in("neck_01")) & (z > scarf_z) & (z < neck + .06 * k))
        if scarf.faces:
            add(cloth(scarf, LINEN, WHITE, .022 * k, .006, .05, seed + 5))
    else:
        bodice = body.helper("helper-tights", top & (z > waist - .06 * k))
        add(cloth(bodice, WOOL, COAT, .012 * k, .005, .10, seed, 1))
        skirt = body.helper("helper-skirt", z < waist + .09 * k)
        low = max(skirt.at[:, 2].min(), .05)
        skirt = cloth(skirt, WOOL, LOWER, .012 * k, .004, .2, seed, 2)
        add(pleat(skirt, waist + .02, low, 17, .020 * k, .07 * k, seed))
        stocking = body.helper("helper-tights", is_in("calf") & (z < knee) & (z > ankle - .02 * k))
        add(cloth(stocking, LINEN, WHITE, .004, .001, .05, seed))
        if "shawl" in clothes and not whole:
            shawl = body.helper("helper-tights", ((trunk & (z > j["spine_03"][2] - .02 * k)) | (is_in("upperarm") & (z > j["upperarm_l"][2] - .05 * k))) & (z < neck + .02 * k))
            add(cloth(shawl, WOOL, HAT, .022 * k, .009, .09, seed + 3))
        else:
            collar = body.helper("helper-tights", trunk & (z > neck - .12 * k) & (z < neck + .03 * k))
            add(cloth(collar, LINEN, WHITE, .022 * k, .007, .07, seed + 3))
    if "apron" in clothes and not whole:
        front = y < -.2 * np.abs(x)
        leg = body.helper("helper-skirt", (z < waist + .05 * k) & (z > (knee - .12 * k)) & front & (np.abs(x) < .17 * k + .10 * (waist - z)))
        leg = cloth(leg, LEATHER if sex else LINEN, BOOTS if sex else WHITE, (.022 if sex else .030) * k, .004, .16, seed, 2)
        add(pleat(leg, waist + .02, knee - .12 * k, 9 if sex else 17, .006 * k, (.02 if sex else .075) * k, seed))
        if sex:
            bib = body.helper("helper-tights", trunk & front & (z > waist - .02 * k) & (z < j["spine_03"][2] + .10 * k) & (np.abs(x) < .12 * k))
            add(cloth(bib, LEATHER, BOOTS, .034 * k, .002, .16, seed))

    head = (is_in("head") | is_in("neck_01")) & body.groups["body"]
    ears, brow = j["head"], body.crown
    skull = body.at[is_in("head") & body.groups["body"] & (z > ears[2] + .62 * (brow[2] - ears[2]))]
    low_z, top_z = skull[:, 2].min(), skull[:, 2].max()
    mid = (skull.min(0) + skull.max(0)) / 2
    rx, ry = (skull.max(0) - skull.min(0))[:2] / 2
    if "straw" in clothes or "felt" in clothes:
        straw = "straw" in clothes
        wide, high, wob = (2.05, .085, .035) if straw else (1.65, .075, .10)
        c = lambda h: (mid[0], mid[1], low_z + h * k)
        rings = [(rx * wide * .98, ry * wide * .94, c(.012)), (rx * wide, ry * wide * .95, c(.018)), (rx * 1.35, ry * 1.28, c(.028)),
                 (rx * 1.14, ry * 1.12, c(.035)), (rx * 1.10, ry * 1.08, c(high)), (rx * .9, ry * .9, c(high + .035)),
                 (rx * .45, ry * .45, c(high + .052)), (.002, .002, c(high + .055))]
        rings.insert(0, (rx * 1.1, ry * 1.08, c(.024)))
        hat = lathe(rings, 28, "head", STRAW if straw else WOOL, AS_IS if straw else HAT, wob, seed)
        hat.shade = np.repeat([.45, .7, 1, .9, .72, 1, 1, 1, 1], 28)
        parts.append(wrap_uv(hat))
    if "turban" in clothes:
        parts.append(wrap_uv(wound(mid, rx, ry, low_z, k, LINEN, HAT, seed)))
    if "furhat" in clothes or "furcap" in clothes:
        c = lambda h: (mid[0], mid[1] + .004 * k, low_z + h * k)
        ring = lambda wide, h: (rx * wide, ry * wide * .98, c(h))
        tall = "furcap" in clothes
        # A thick band of fur, and above it a crown of fur or of wool.
        band = lathe([ring(1.08, .004), ring(1.26, .002), ring(1.34, .020), ring(1.30, .044), ring(1.12, .052)], 32, "head", FUR, BOOTS, .02, seed)
        band.shade = np.repeat([.5, .85, 1, 1, .8], 32)
        crown = lathe([ring(1.14, .046), ring(1.22, .070), ring(1.10, .098 if tall else .090), ring(.62, .118 if tall else .104), (.002, .002, c(.122 if tall else .108))],
                      32, "head", WOOL if tall else FUR, COAT if tall else BOOTS, .04, seed + 1)
        crown.shade = np.repeat([.6, .95, 1, 1, .9], 32)
        parts += [wrap_uv(band), wrap_uv(crown)]
    if "veil" in clothes or "kerchief" in clothes:
        # One cloth over the hair and about the neck, leaving the face free.
        bare = body.groups["body"] & (is_in("head") | is_in("neck_01"))
        faces = [tuple(p.vertices) for p in body.ob.data.polygons if all(bare[v] for v in p.vertices)]
        under = Part(body.at, faces, body.weights).keep(faces)
        chin, crown = j["head"][2] - .035 * k, top_z
        base = neck + .012 * k
        heights = np.concatenate([np.linspace(crown - .002, crown - .03 * k, 5), np.linspace(crown - .045 * k, base, 15)])
        middle = lambda z: np.array([mid[0], np.interp(z, [neck, low_z], [j["neck_01"][1] - .005 * k, mid[1]])])
        # The opening is widest at the cheeks and closes over the brow and under the chin.
        gap = lambda z: np.interp(z, [chin - .012 * k, chin + .012 * k, ears[2] + .03 * k, low_z + .012 * k, low_z + .030 * k], [0, .62, .95, .88, 0] if "veil" in clothes else [0, .80, 1.2, 1.05, 0])
        hood = round_about([under], middle, heights, .013 * k, LINEN, HAT, 44, gap, seed + 7, .004, .97)
        top = lathe([(rx * .62, ry * .62, (mid[0], mid[1], crown + .008 * k)), (.002, .002, (mid[0], mid[1], crown + .016 * k))], 28, "head", LINEN, HAT)
        add(hood)
        parts.append(wrap_uv(top))
    if "cap" in clothes:
        # A linen cap over the hair, leaving the face free.
        face_y = j["head"][1] - .035 * k
        pick = body.groups["body"] & is_in("head") & (z > ears[2] + .015 * k) & ((y > face_y) | (z > low_z + .026 * k))
        faces = [tuple(p.vertices) for p in body.ob.data.polygons if all(pick[v] for v in p.vertices)]
        cap = cloth(Part(body.at, faces, body.weights).keep(faces), LINEN, WHITE, .024 * k, .005, .05, seed, 0)
        band = body.groups["body"] & is_in("head") & (z > low_z + .010 * k) & (y < mid[1] + .02)
        faces = [tuple(p.vertices) for p in body.ob.data.polygons if all(band[v] for v in p.vertices)]
        parts.append(wrap_uv(cloth(Part(body.at, faces, body.weights).keep(faces), WOOL, HAIR, .007 * k, .002, .02, seed, 0)))
        cap.at[:, 1] += np.clip(cap.at[:, 1] - mid[1], 0, 1) * .25
        add(cap)
    return parts, head


def long_dress(body, clothes, sex, k, seed, add, at):
    """Robes, belted tunics and pinafores: a top, a skirt from the same cloth, and what shows below."""
    is_in, trunk, top, arms, hip, knee, ankle, waist, neck, j = (at[n] for n in (
        "is_in", "trunk", "top", "arms", "hip", "knee", "ankle", "waist", "neck", "j"))
    x, y, z = body.at.T
    robe, tunic, pinafore = (n in clothes for n in ("robe", "tunic", "pinafore"))
    linen = robe or "linen" in clothes
    fabric, tint = (LINEN if linen else WOOL), (WHITE if tunic and linen else COAT)
    if pinafore:
        fabric, tint = WOOL, COAT
        # A whole shirt, so that nothing is bare between straps and sleeves.
        add(cloth(body.helper("helper-tights", top & (z > waist - .02 * k)), LINEN, WHITE, .016 * k, .007, .09, seed + 2))
    upper = trunk & (z < neck - .06 * k) & (np.abs(x) < .150 * k) if pinafore else top
    bodice = body.helper("helper-tights", upper & (z > waist - .06 * k))
    # Loose cloth does not follow the body.
    soften(bodice, 10 if robe else 1 if pinafore else 5)
    bodice = cloth(bodice, fabric, tint, (.024 if robe else .036 if pinafore else .020) * k, .009 if robe else .004, .11, seed)
    if robe:
        bodice = wide_sleeves(bodice, body, .045 * k)
    add(bodice)
    # How far down the skirt goes.
    end = knee + .02 * k if tunic else ankle + (.16 if "short" in clothes else .03) * k
    skirt = body.helper("helper-skirt", (z < waist + .09 * k) & (z > end))
    skirt = cloth(skirt, fabric, tint, .022 * k, .005, .18, seed, 2)
    folds, deep, flare = (13, .016, .045) if robe else (11, .013, .060) if tunic else (17, .020, .080)
    skirt = pleat(skirt, waist + .02, end, folds, deep * k, flare * k, seed)
    add(skirt)
    if "apron" in clothes:
        # Cut from the skirt itself, a little further out, so that no fold comes through.
        c = skirt.at
        rim = c[:, 2].min()
        low = rim + (.03 if tunic else .22) * k
        front = (c[:, 1] < -.2 * np.abs(c[:, 0])) & (np.abs(c[:, 0]) < .15 * k + .12 * (waist - c[:, 2])) & (c[:, 2] > low)
        faces = [f for f in skirt.faces if all(front[v] for v in f)]
        apron = Part(c + skirt.normals() * .009 * k, faces, skirt.weights, skirt.uv, *((LEATHER, BOOTS) if tunic else (LINEN, WHITE)))
        apron.shade = skirt.shade
        add(apron.keep(faces))
    if "band" in clothes:
        rim = skirt.at[:, 2].min()
        for low, high in ((rim + .004, rim + .050 * k), (rim + .062 * k, rim + .082 * k)):
            band = band_of(skirt, low, high, WOOL, HAT)
            if band:
                add(band)
        collar = body.helper("helper-tights", (trunk | is_in("neck_01")) & (z > neck - .05 * k) & (z < neck + .03 * k))
        add(cloth(soften(collar, 3), WOOL, HAT, .031 * k, .003, .07, seed + 6))
    if not pinafore:
        wide = .024 if "belt" in clothes else .045
        heights = np.linspace(waist + wide * k, waist - wide * k, 5)
        middle = lambda z: np.array([0.0, j["spine_02"][1]])
        kind = (LEATHER, BOOTS) if "belt" in clothes else (LINEN, HAT) if "sash" in clothes else (fabric, tint)
        add(round_about([bodice, skirt], middle, heights, .006 * k, *kind, seed=seed + 8, loose=.001 if "belt" in clothes else .004))
    # Below: a second, longer skirt, or breeches and wrapped shins; under a robe loose trousers.
    if "long" in clothes:
        under = cloth(body.helper("helper-skirt", (z < knee + .16 * k) & (z > ankle + .04 * k)), WOOL, LOWER, .012 * k, .004, .2, seed + 9, 2)
        add(pleat(under, knee + .16 * k, ankle + .04 * k, 15, .015 * k, .045 * k, seed + 9))
    for s in "lr":
        near = np.sign(x) == np.sign(j["thigh_" + s][0])
        leg = near & is_in("calf") & (z > ankle - .02 * k)
        if tunic and "long" not in clothes:
            breeches = body.helper("helper-tights", near & (is_in("thigh") | is_in("calf")) & (z > knee - .08 * k) & (z < hip))
            add(cloth(breeches, WOOL, LOWER, .012 * k, .006, .09, seed), j["thigh_" + s][0])
        wraps = cloth(body.helper("helper-tights", leg & (z < knee + .02 * k)), LINEN if robe else WOOL, WHITE, .009 * k, .004, .05, seed + 1)
        # Bands wound round the shin.
        wraps.shade = np.clip(wraps.shade * (.82 + .18 * np.sin(wraps.at[:, 2] / (.011 * k))), .5, 1) if tunic else wraps.shade
        add(wraps, j["calf_" + s][0])
    if "fleece" in clothes:
        vest = body.helper("helper-tights", trunk & (z > hip - .01 * k) & (z < neck - .02 * k) & (np.abs(x) < .165 * k))
        add(cloth(vest, FUR, WHITE, .036 * k, .010, .07, seed + 4))
    if "shawl" in clothes:
        shawl = body.helper("helper-tights", ((trunk & (z > j["spine_03"][2] - .03 * k)) | (is_in("upperarm") & (z > j["upperarm_l"][2] - .08 * k)))
                            & (z < neck + .02 * k))
        add(cloth(soften(shawl, 8), WOOL, LOWER, .056 * k, .010, .10, seed + 3))
    if {"veil", "turban"} & set(clothes):
        # The end of the head cloth, laid about neck and shoulders.
        low = .11 if "veil" in clothes else .08
        cape = body.helper("helper-tights", (trunk | is_in("neck_01")) & (z > neck - low * k) & (z < neck + .05 * k))
        add(cloth(soften(cape, 4), LINEN, HAT, (.066 if "shawl" in clothes else .040) * k, .008, .06, seed + 5))


# ---------------------------------------------------------------- skin pages

def skin(body, spec, layer):
    """Head, neck and bare hands or forearms, their piece of the skin scan packed on one page."""
    from PIL import Image, ImageDraw, ImageFilter
    main = body.weights.argmax(1)
    z = body.at[:, 2]
    hands = np.isin(main, [B["hand_l"], B["hand_r"], B["lowerarm_l"], B["lowerarm_r"]])
    head = np.isin(main, [B["head"], B["neck_01"]]) | (z > body.joint[B["neck_01"]][2] - .10)
    part = part_of(body.ob, body.groups["body"] & (hands | head), layer)
    scan, _, tone = spec[6].partition("*")
    image = Image.open(body.work / "packs" / (SKIN.format(scan).rsplit("/", 1)[0]) /
                       skin_file(body.work, scan)).convert("RGB")
    if tone:
        # Darker or ruddier than the scans there are.
        image = Image.fromarray((np.asarray(image) * [float(t) for t in tone.split(",")]).astype("uint8"))
    size = image.size[0]
    root = list(range(len(part.at)))

    def find(v):
        while root[v] != v:
            root[v] = root[root[v]]
            v = root[v]
        return v
    for f in part.faces:
        for v in f[1:]:
            root[find(v)] = find(f[0])
    groups = {}
    for v in range(len(part.at)):
        groups.setdefault(find(v), []).append(v)
    # Only skin that shows goes on the page: the rest of the scan is painted over.
    seen = Image.new("L", image.size, 0)
    draw = ImageDraw.Draw(seen)
    for f in part.faces:
        draw.polygon([(part.uv[v][0] * size, (1 - part.uv[v][1]) * size) for v in f], fill=255, outline=255)
    seen = seen.filter(ImageFilter.MaxFilter(9))
    tone = tuple(int(c) for c in np.asarray(image)[np.asarray(seen) > 0].mean(0))
    image = Image.composite(image, Image.new("RGB", image.size, tone), seen)
    page = Image.new("RGB", (1024, 1024), tone)
    # The largest piece is the head and gets most of the page; the others fill the column beside it.
    boxes = []
    for vs in groups.values():
        uv = part.uv[vs]
        boxes.append((np.prod(uv.max(0) - uv.min(0)), vs, uv.min(0) - .003, uv.max(0) + .003))
    boxes.sort(key=lambda b: -b[0])
    slots, rest = [(0, 0, 704, 1024)], boxes[1:]
    share = [(b[0] ** .5) for b in rest]
    top, column = 0, 1004
    for a in range(0, len(rest), 2):
        pair = share[a:a + 2]
        high = int(column * max(pair) / sum(max(share[c:c + 2]) for c in range(0, len(rest), 2)))
        for c in range(len(pair)):
            slots.append((704 + 160 * c, top, 158, max(high - 2, 4)))
        top += high
    for (_, vs, lo, hi), (left, top, wide, high) in zip(boxes, slots):
        crop = image.crop((int(lo[0] * size), int((1 - hi[1]) * size), max(int(hi[0] * size), int(lo[0] * size) + 2),
                           max(int((1 - lo[1]) * size), int((1 - hi[1]) * size) + 2)))
        page.paste(crop.resize((wide, high), Image.LANCZOS), (left, top))
        t = (part.uv[vs] - lo) / (hi - lo)
        part.uv[vs] = np.stack([(left + t[:, 0] * wide) / 1024, (top + (1 - t[:, 1]) * high) / 1024], 1)
    print("  skin pieces", len(boxes))
    return part, page


def skin_file(work, name):
    for line in (work / "packs" / SKIN.format(name)).read_text().splitlines():
        if line.startswith("diffuseTexture"):
            return line.split(None, 1)[1].strip()
    raise SystemExit(f"no texture in {name}")


def eyes(body, layer):
    """The eyeballs, coloured from the page's spare corner by shade: white, iris, pupil."""
    parts = []
    for s in "lr":
        g = body.groups[f"helper-{s}-eye"]
        faces = [tuple(p.vertices) for p in body.ob.data.polygons if all(g[v] for v in p.vertices)]
        eye = Part(body.at, faces, body.weights).keep(faces)
        eye.weights[:] = 0
        eye.weights[:, B["head"]] = 1
        eye = refine(eye, 1)
        c = eye.at.mean(0)
        front = eye.at[:, 1].min()
        r = np.hypot(eye.at[:, 0] - c[0], eye.at[:, 2] - c[2]) / max(c[1] - front, 1e-4)
        r = np.where(eye.at[:, 1] > c[1], 2, r)
        # A strip on the page: see `eye_strip`.
        eye.uv = np.stack([(706 + np.clip(r, 0, 1) * 60) / 1024, np.full(len(r), 1018 / 1024)], 1)
        eye.layer = layer
        parts.append(eye)
    return parts


def eye_strip(page, colour):
    for i in range(64):
        r = i / 60
        c = (18, 14, 12) if r < .16 else colour if r < .42 else (206, 196, 186)
        for j in range(12):
            page.putpixel((704 + i, 1012 + j), c)


# ---------------------------------------------------------------- levels of detail

def merged(parts):
    at, uv, look, weights, tris, normal = [], [], [], [], [], []
    base = 0
    for p in parts:
        at.append(p.at); uv.append(p.uv); weights.append(p.weights); normal.append(p.normals())
        n = len(p.at)
        look.append(np.stack([np.full(n, p.layer), np.full(n, p.tint), p.shade * 255, np.full(n, 0)], 1))
        tris.append(p.triangles() + base)
        base += n
    return [np.vstack(a) for a in (at, uv, look, weights, tris, normal)]


def reduced(part, share):
    """One part with about `share` of its triangles, by Blender's decimation."""
    import bpy
    tris = part.triangles()
    if share >= 1 or len(tris) < 40:
        return part
    me = bpy.data.meshes.new("p")
    me.from_pydata(part.at.tolist(), [], tris.tolist())
    layer = me.uv_layers.new(name="uv")
    layer.data.foreach_set("uv", part.uv[tris.ravel()].astype("f4").ravel())
    ob = bpy.data.objects.new("p", me)
    bpy.context.scene.collection.objects.link(ob)
    for b in range(len(BONES)):
        g = ob.vertex_groups.new(name=BONES[b])
        for v in np.nonzero(part.weights[:, b] > .004)[0]:
            g.add([int(v)], float(part.weights[v, b]), "REPLACE")
    shade = ob.vertex_groups.new(name="shade")
    for v, s in enumerate(part.shade):
        shade.add([v], float(max(s, .01)), "REPLACE")
    # Weld seams first, or decimation tears them open.
    weld = ob.modifiers.new("w", "WELD")
    weld.merge_threshold = 1e-5
    mod = ob.modifiers.new("d", "DECIMATE")
    mod.ratio = share
    done = ob.evaluated_get(bpy.context.evaluated_depsgraph_get())
    out_mesh = done.to_mesh()
    at = np.array([v.co for v in out_mesh.vertices])
    weights, shades = np.zeros((len(at), len(BONES))), np.ones(len(at))
    for v in out_mesh.vertices:
        for g in v.groups:
            if g.group < len(BONES):
                weights[v.index, g.group] = g.weight
            else:
                shades[v.index] = g.weight
    weights /= np.maximum(weights.sum(1, keepdims=True), 1e-9)
    ids, order, uv, faces = {}, [], [], []
    data = out_mesh.uv_layers[0].data
    for poly in out_mesh.polygons:
        f = []
        for v, l in zip(poly.vertices, poly.loop_indices):
            t = tuple(np.round(data[l].uv, 4))
            if (v, t) not in ids:
                ids[v, t] = len(order)
                order.append(v); uv.append(t)
            f.append(ids[v, t])
        faces.append(tuple(f))
    done.to_mesh_clear()
    bpy.data.objects.remove(ob)
    bpy.data.meshes.remove(me)
    if not faces:
        return part
    out = Part(at[order], faces, weights[order], np.array(uv), part.layer, part.tint)
    out.shade = shades[order]
    return out


def pack(parts):
    at, uv, look, weights, tris, normal = merged(parts)
    v = np.zeros(len(at), VERTEX)
    # From z up, facing -y, to y up, facing -z.
    turn = lambda a: np.stack([-a[:, 0], a[:, 2], a[:, 1]], 1)
    v["at"], v["normal"], v["uv"] = turn(at), turn(normal), uv
    v["look"] = np.clip(np.round(look), 0, 255)
    best = np.argsort(-weights, axis=1)[:, :4]
    w = np.take_along_axis(weights, best, 1)
    w /= w.sum(1, keepdims=True)
    q = np.round(w * 255).astype(int)
    q[:, 0] += 255 - q.sum(1)
    v["bones"], v["weights"] = best, q
    return v, tris.astype("<u4")


def write_mesh(out, v, tris):
    out.write(struct.pack("<II", len(v), tris.size))
    out.write(v.tobytes())
    out.write(tris.tobytes())


# ---------------------------------------------------------------- motions
# Everything here is in the game's axes: x right, y up, facing -z, for a figure
# whose hips are 1 high; lengths scale with each figure's legs. After the bones comes one
# more matrix that puts the prop of the motion in its place.

def rot(axis, a):
    axis = np.asarray(axis, float) / np.linalg.norm(axis)
    x, y, z = axis
    c, s = math.cos(a), math.sin(a)
    K = np.array([[0, -z, y], [z, 0, -x], [-y, x, 0]])
    return np.eye(3) + s * K + (1 - c) * K @ K


def pitch(a):
    """Positive leans forward."""
    return rot((1, 0, 0), -a)


yaw_ = lambda a: rot((0, 1, 0), a)
roll_ = lambda a: rot((0, 0, 1), a)


def align(a, b):
    a, b = a / np.linalg.norm(a), b / np.linalg.norm(b)
    v = np.cross(a, b)
    s = np.linalg.norm(v)
    return np.eye(3) if s < 1e-8 else rot(v / s, math.atan2(s, a @ b))


def bend(root, l1, l2, target, pole):
    """Middle joint and end of a two-bone limb reaching for `target`, bending towards `pole`."""
    d = target - root
    n = np.linalg.norm(d)
    reach = min(max(n, abs(l1 - l2) + 1e-3), (l1 + l2) * .999)
    d = d / max(n, 1e-6)
    a = (l1 * l1 - l2 * l2 + reach * reach) / (2 * reach)
    h = math.sqrt(max(l1 * l1 - a * a, 0))
    p = pole - d * (pole @ d)
    p /= max(np.linalg.norm(p), 1e-6)
    return root + d * a + p * h, root + d * reach


class Pose:
    def __init__(self):
        self.drop, self.shift, self.side = 0.0, 0.0, 0.0
        self.hips = np.eye(3)
        self.spine = np.eye(3)      # spread over three joints
        self.head = np.eye(3)
        self.foot = {"l": np.array([-.11, 0, 0.0]), "r": np.array([.11, 0, 0.0])}
        self.tilt = {"l": 0.0, "r": 0.0}    # of the foot, toes down positive
        # Hands from the shoulders, in arm lengths, before the spine turns them.
        self.hand = {"l": np.array([-.13, -.96, -.08]), "r": np.array([.13, -.96, -.08])}
        self.elbow = {"l": np.array([-.5, -.2, 1]), "r": np.array([.5, -.2, 1])}
        self.shaft = None
        self.place = {}             # hands at fixed places instead, in leg lengths
        self.grip = {"l": None, "r": None}  # direction of the fingers, else the forearm's


def third(R):
    """A third of a rotation."""
    a = math.acos(max(-1, min(1, (np.trace(R) - 1) / 2)))
    if a < 1e-6:
        return np.eye(3)
    axis = np.array([R[2, 1] - R[1, 2], R[0, 2] - R[2, 0], R[1, 0] - R[0, 1]]) / (2 * math.sin(a))
    return rot(axis, a / 3)


def solve(joint, tip, p):
    """Skinning matrices of one figure in one pose. `joint` are its resting joints."""
    J = {n: joint[i] for n, i in B.items()}
    leg = J["thigh_l"][1]
    R, T = {}, {}

    def hang(name, turn):
        i = B[name]
        parent = BONES[PARENT[i]]
        T[name] = T[parent] + R[parent] @ (J[name] - J[parent])
        R[name] = turn

    R["pelvis"] = p.hips
    T["pelvis"] = J["pelvis"] + np.array([p.side, -p.drop, p.shift]) * leg
    step = third(p.spine)
    hang("spine_01", R["pelvis"] @ step)
    hang("spine_02", R["spine_01"] @ step)
    hang("spine_03", R["spine_02"] @ step)
    half = third(p.head)
    hang("neck_01", R["spine_03"] @ half)
    hang("head", R["neck_01"] @ half @ half)
    for s in "lr":
        hang("clavicle_" + s, R["spine_03"])
        up, low, hand = "upperarm_" + s, "lowerarm_" + s, "hand_" + s
        T[up] = T["clavicle_" + s] + R["clavicle_" + s] @ (J[up] - J["clavicle_" + s])
        l1, l2 = np.linalg.norm(J[low] - J[up]), np.linalg.norm(J[hand] - J[low])
        target = T[up] + R["spine_03"] @ (p.hand[s] * (l1 + l2))
        if s in p.place:
            target = p.place[s] * leg
        elbow, wrist = bend(T[up], l1, l2, target, R["spine_03"] @ p.elbow[s])
        R[up], T[low] = align(J[low] - J[up], elbow - T[up]), elbow
        R[low], T[hand] = align(R[up] @ (J[hand] - J[low]), wrist - elbow) @ R[up], wrist
        points = wrist - elbow if p.grip[s] is None else R["spine_03"] @ p.grip[s]
        R[hand] = align(R[low] @ (tip[s] - J[hand]), points) @ R[low]

        thigh, calf, foot, ball = (n + s for n in ("thigh_", "calf_", "foot_", "ball_"))
        T[thigh] = T["pelvis"] + R["pelvis"] @ (J[thigh] - J["pelvis"])
        l1, l2 = np.linalg.norm(J[calf] - J[thigh]), np.linalg.norm(J[foot] - J[calf])
        # The ankle over a foot that may stand on its toes or heel.
        want, tilt = p.foot[s] * leg, p.tilt[s]
        turn = pitch(tilt)
        pivot = J[ball] if tilt > 0 else np.array([J[foot][0], 0, J[foot][2] + .04])
        ankle = np.array([want[0], want[1], want[2]]) + (pivot - [J[foot][0], 0, J[foot][2]]) + turn @ (J[foot] - pivot)
        knee, end = bend(T[thigh], l1, l2, ankle, R["pelvis"] @ np.array([(.12 if s == "r" else -.12), 0, -1.0]))
        R[thigh], T[calf] = align(J[calf] - J[thigh], knee - T[thigh]), knee
        R[calf], T[foot] = align(R[thigh] @ (J[foot] - J[calf]), end - knee) @ R[thigh], end
        R[foot] = turn
        T[ball] = T[foot] + R[foot] @ (J[ball] - J[foot])
        R[ball] = np.eye(3) if tilt > 0 else turn
    out = np.zeros((len(BONES) + 1, 3, 4))
    for n, i in B.items():
        out[i, :, :3] = R[n]
        out[i, :, 3] = T[n] - R[n] @ J[n]
    # The fist is halfway to the fingertips; a shaft runs through both, or up from the right one.
    fist = {s: T["hand_" + s] + R["hand_" + s] @ (tip[s] - J["hand_" + s]) * .8 for s in "lr"}
    if p.shaft == "both":
        along = fist["l"] - fist["r"]
    elif p.shaft == "right":
        fore = R["hand_r"] @ (tip["r"] - J["hand_r"])
        along = np.cross(fore, R["spine_03"] @ np.array([-1.0, 0, 0]))
    else:
        out[-1, :, :3] = np.eye(3) * leg / .86
        out[-1, 2, 3] = p.shift * leg
        return out
    up = along / np.linalg.norm(along)
    ahead = R["pelvis"] @ np.array([0, 0, -1.0]) + np.array([0, -1.2, 0])
    back = -(ahead - up * (up @ ahead))
    back /= np.linalg.norm(back)
    out[-1, :, :3] = np.stack([np.cross(up, back), up, back], 1)
    out[-1, :, 3] = fist["r"]
    return out


def smooth(a, b, x):
    t = min(max((x - a) / (b - a), 0), 1)
    return t * t * (3 - 2 * t)


# Metres of ground one cycle covers, for hips 1 metre high; figures.rs has the same.
STRIDE = {"walk": 1.5, "run": 2.6, "weak": 0.8}


def gait(t, stride, stance, lift, run=0.0, stoop=0.0):
    p = Pose()
    for s, off in (("l", 0.0), ("r", 0.5)):
        u = (t + off) % 1
        half = stride * stance / 2
        x = -.075 if s == "l" else .075
        if u < stance:
            v = u / stance
            z, y = -half + 2 * half * v, 0.0
            tilt = -.32 * (1 - run) * (1 - smooth(0, .18, v)) + .75 * smooth(.68, 1, v)
        else:
            v = (u - stance) / (1 - stance)
            e = v * v * (3 - 2 * v)
            z = half - 2 * half * e
            y = lift * math.sin(math.pi * v) * (1 - .35 * v) + run * .28 * math.sin(math.pi * min(v * 1.4, 1))
            tilt = .75 * (1 - smooth(0, .45, v)) - .32 * (1 - run) * smooth(.6, 1, v)
        p.foot[s], p.tilt[s] = np.array([x, y, z]), tilt
    w = 2 * math.pi * t
    bob = math.cos(2 * w - .5)
    p.drop = .035 + .018 * bob + .06 * run + stoop * .05
    p.side = -.018 * math.sin(w)
    swing = math.cos(w)
    p.hips = yaw_(.09 * swing) @ roll_(.035 * math.sin(w)) @ pitch(.03 + .12 * run)
    p.spine = yaw_(-.20 * swing) @ pitch(.03 + .10 * run + stoop)
    p.head = yaw_(.09 * swing) @ pitch(-.03 - .10 * run - .45 * stoop)
    for s, sign in (("l", 1), ("r", -1)):
        a = -sign * swing * (.36 + .5 * run) * (1 - stoop)
        b = .16 + .95 * run + .12 * max(a, 0)
        x = -.12 if s == "l" else .12
        p.hand[s] = np.array([x * (1 + .2 * run), -math.cos(a) * (.96 - .30 * run) + b * .12, -math.sin(a) * .9 - .10 - .22 * run])
        p.elbow[s] = np.array([-.35 if s == "l" else .35, -.3, 1])
    return p


def tool_hands(p, right, angle, gap):
    """Both hands on a shaft that rises by `angle` ahead of the right one, the left `gap` further along."""
    p.shaft = "both"
    p.place["r"] = np.asarray(right, float)
    p.place["l"] = p.place["r"] + gap * np.array([-.12, math.sin(angle), -math.cos(angle)])
    for s, x in (("l", -1), ("r", 1)):
        p.elbow[s] = np.array([.8 * x, -.7, .4])


def stroke(t, up=.58):
    """0 raised to 1 struck: slow up, a short wait, fast down."""
    if t < up:
        return 1 - smooth(0, up * .85, t)
    return smooth(up + .02, up + .17, t)


def clip(name, t):
    w = 2 * math.pi * t
    p = Pose()
    breath = math.sin(w)
    if name in ("walk", "run", "weak"):
        if name == "walk":
            return gait(t, STRIDE["walk"], .61, .055)
        if name == "run":
            return gait(t, STRIDE["run"], .38, .10, 1.0)
        return gait(t, STRIDE["weak"], .70, .025, 0.0, .38)
    if name in ("stand", "talk"):
        p.side = .035 * math.sin(w) + .02
        p.drop = .012
        p.hips = roll_(-.04 * math.sin(w) - .02) @ yaw_(.05 * math.sin(w))
        p.spine = pitch(.02 + .012 * math.sin(2 * w)) @ roll_(.05 * math.sin(w) + .02)
        p.head = yaw_(.22 * math.sin(w + 1)) @ pitch(.05 + .04 * math.sin(2 * w + 1))
        p.foot = {"l": np.array([-.12, 0, .05]), "r": np.array([.13, 0, -.05])}
        if name == "stand":
            p.hand["l"] = np.array([.10, -.72, -.40])
            p.hand["r"] = np.array([-.10, -.70, -.42])
        else:
            beat = max(0, math.sin(w * 2)) * (math.sin(w) > -.3)
            p.hand["r"] = np.array([.06, -.72 + .26 * beat, -.42 - .22 * beat + .04 * math.sin(w * 6) * beat])
            p.hand["l"] = np.array([.02, -.74, -.36 - .05 * breath])
            p.head = p.head @ pitch(.07 * math.sin(w * 3))
        return p
    if name in ("hoe", "chop", "hammer"):
        s = stroke(t)
        if name == "hoe":
            p.drop, p.shift = .10 + .05 * s, .02
            p.spine = pitch(.30 + .42 * s) @ yaw_(.18)
            p.hips = pitch(.14 + .16 * s)
            tool_hands(p, (.15, 1.0 - .05 * s, -.30 - .06 * s), .65 - 1.47 * s, .42)
        elif name == "chop":
            p.drop, p.shift = .06 + .13 * s, .02
            p.spine = pitch(-.10 + .72 * s) @ yaw_(.55 * (1 - s) - .06)
            p.hips = pitch(.05 + .28 * s) @ yaw_(.20 * (1 - s))
            tool_hands(p, (.12 - .08 * s, 1.38 - .60 * s, -.36 - .22 * s), 1.9 - 2.2 * s, .28)
        else:
            p.drop, p.shaft = .05, "right"
            p.spine = pitch(.30 + .10 * s)
            p.hand["r"] = np.array([.02, .10 - .52 * s, -.50 - .20 * s])
            p.elbow["r"] = np.array([.9, -.6, .5])
            p.hand["l"] = np.array([.16, -.52, -.62])
        p.head = pitch(-.02 + .10 * s)
        p.foot = {"l": np.array([-.17, 0, -.20]), "r": np.array([.17, 0, .18])}
        return p
    if name == "sit":
        # On a stool, forearms on the thighs.
        p.drop, p.shift = .50, .10
        p.hips = pitch(-.02)
        p.spine = pitch(.24 + .015 * math.sin(2 * w))
        p.head = yaw_(.25 * math.sin(w)) @ pitch(-.10)
        p.foot = {"l": np.array([-.17, 0, -.40]), "r": np.array([.17, 0, -.44])}
        p.hand["l"] = np.array([.08, -.62, -.52])
        p.hand["r"] = np.array([-.08, -.62, -.55])
        return p
    # play: hopping along with loose arms
    p = gait(t, 1.3, .46, .12, .45)
    p.drop -= .06 + .09 * abs(math.sin(w))
    for s, x in (("l", -1), ("r", 1)):
        p.hand[s] = p.hand[s] + np.array([.22 * x, .18 + .12 * math.sin(2 * w), 0])
        p.foot[s][1] += .09 * abs(math.sin(w))
    return p


def motions(joint, tip):
    return np.array([[solve(joint, tip, clip(c, f / FRAMES)) for f in range(FRAMES)] for c in CLIPS])


# ---------------------------------------------------------------- props

def stick(a, b, r, layer, tint, sides=6):
    a, b = np.asarray(a, float), np.asarray(b, float)
    d = (b - a) / np.linalg.norm(b - a)
    u = np.cross(d, [0.3, 1, 0.2])
    u /= np.linalg.norm(u)
    v = np.cross(d, u)
    at, uv = [], []
    for e, end in enumerate((a, b)):
        for k in range(sides + 1):
            t = 2 * math.pi * k / sides
            at.append(end + r * (math.cos(t) * u + math.sin(t) * v))
            uv.append((k / sides * .3, e * np.linalg.norm(b - a) / .5))
    n = sides + 1
    faces = [(k, k + 1, n + k + 1, n + k) for k in range(sides)]
    faces += [tuple(range(sides - 1, -1, -1)), tuple(n + k for k in range(sides))]
    return at, uv, faces, layer, tint


def slab(lo, hi, layer, tint):
    lo, hi = np.asarray(lo, float), np.asarray(hi, float)
    at, uv, faces = [], [], []
    for axis in range(3):
        for side in (0, 1):
            a, b = (axis + 1) % 3, (axis + 2) % 3
            base = len(at)
            for p, q in ((0, 0), (1, 0), (1, 1), (0, 1)):
                c = np.zeros(3)
                c[axis] = (lo, hi)[side][axis]
                c[a] = (lo, hi)[p][a]
                c[b] = (lo, hi)[q][b]
                at.append(c)
                uv.append((c[a] / .4, c[b] / .4))
            f = (base, base + 1, base + 2, base + 3)
            faces.append(f if side else f[::-1])
    return at, uv, faces, layer, tint


def prop(pieces):
    """A thing in its own frame, moved by the prop bone; `tint` 255 is wood and 254 iron, see people.wesl."""
    rows, tris = [], []
    for at, uv, faces, layer, tint in pieces:
        at = np.array(at)
        base = len(rows)
        for f in faces:
            n = np.cross(at[f[1]] - at[f[0]], at[f[2]] - at[f[0]])
            n = n / max(np.linalg.norm(n), 1e-9)
            start = len(rows)
            rows += [(at[v], n, uv[v], (layer, tint, 230, 0)) for v in f]
            tris += [(start, start + i, start + i + 1) for i in range(1, len(f) - 1)]
    v = np.zeros(len(rows), VERTEX)
    for i, (a, n, u, l) in enumerate(rows):
        v[i] = (a, n, u, l, (len(BONES), 0, 0, 0), (255, 0, 0, 0))
    return v, np.array(tris, "<u4")


WOOD, IRON = 255, 254


def props():
    """Held where the shaft passes the right hand, blade along -z at the upper end; the stool on the ground."""
    hoe = [stick((0, -.25, 0), (0, 1.15, 0), .016, LEATHER, WOOD), slab((-.08, 1.08, -.20), (.08, 1.10, .02), LEATHER, IRON)]
    axe = [stick((0, -.10, 0), (0, .72, 0), .017, LEATHER, WOOD), slab((-.016, .60, -.17), (.016, .72, .04), LEATHER, IRON)]
    hammer = [stick((0, -.08, 0), (0, .30, 0), .014, LEATHER, WOOD), slab((-.022, .27, -.075), (.022, .32, .065), LEATHER, IRON)]
    stool = [slab((-.20, .37, -.17), (.20, .41, .17), LEATHER, WOOD)]
    stool += [stick((x * .15, .38, z * .12), (x * .19, 0, z * .16), .018, LEATHER, WOOD) for x in (-1, 1) for z in (-1, 1)]
    return [prop(p) for p in (hoe, axe, hammer, stool)]


# ---------------------------------------------------------------- pictures

def page_of(path, grey=None, size=1024):
    from PIL import Image
    im = Image.open(path)
    if im.mode.startswith("I"):
        im = Image.fromarray((np.asarray(im) >> 8).astype("uint8"))
    im = im.convert("RGBA").resize((size, size), Image.LANCZOS)
    if grey is not None:
        # Fabric and hair become grey around `grey`, so that a tint decides their colour.
        a = np.asarray(im).astype(float)
        lum = a[..., :3] @ [.3, .59, .11]
        ok = a[..., 3] > 40
        lum = np.clip((lum - lum[ok].mean()) * 1.1 + grey, 0, 255)
        a[..., :3] = lum[..., None]
        im = Image.fromarray(a.astype("uint8"))
    return im


def grow(im):
    """Fill the colour under transparent texels, so that mipmaps have no dark fringe."""
    from PIL import Image, ImageFilter
    a = np.asarray(im).astype(float)
    alpha = a[..., 3:] / 255
    rgb, w = a[..., :3] * alpha, alpha
    for r in (2, 8, 32, 128):
        blur = lambda x: np.asarray(Image.fromarray(np.clip(x, 0, 255).astype("uint8")).filter(ImageFilter.GaussianBlur(r)), float)
        c, m = blur(rgb), blur(np.repeat(w * 255, 3, 2)) / 255
        fill = c / np.maximum(m, .02)
        rgb = np.where(w > .5, rgb, np.where(m > .02, fill, rgb))
        w = np.where((w > .5) | (m[..., :1] > .02), 1.0, w)
    a[..., :3] = rgb
    return Image.fromarray(np.clip(a, 0, 255).astype("uint8"))


def ktx_array(ktx, pages, out, srgb):
    import tempfile
    with tempfile.TemporaryDirectory() as tmp:
        names = []
        for i, p in enumerate(pages):
            names.append(f"{tmp}/{i:02}.png")
            p.save(names[-1])
        fmt, tf = ("R8G8B8A8_SRGB", "srgb") if srgb else ("R8G8B8A8_UNORM", "linear")
        subprocess.run([ktx, "create", "--format", fmt, "--assign-oetf", tf, "--assign-primaries", "bt709",
                        "--generate-mipmap", "--layers", str(len(names)), "--encode", "uastc", "--uastc-quality", "1",
                        *names, f"{tmp}/raw.ktx2"], check=True)
        subprocess.run([ktx, "transcode", "--target", "bc7", "--zstd", "19", f"{tmp}/raw.ktx2", str(out)], check=True)
    print(out.name, round(out.stat().st_size / 1e6, 1), "MB")


# ---------------------------------------------------------------- all together

def hair_texture(work, asset):
    folder = (work / "packs" / asset).parent
    for mat in sorted(folder.glob("*.mhmat")):
        for line in mat.read_text().splitlines():
            if line.startswith("diffuseTexture"):
                return folder / line.split(None, 1)[1].strip()
    raise SystemExit(f"no texture for {asset}")


def main():
    ktx, work = os.path.abspath(sys.argv[1]), Path(sys.argv[2]).resolve()
    preview = "preview" in sys.argv
    fetch(work)
    start_blender(work)
    asked = [a for a in sys.argv[3:] if a in PEOPLES]
    for name, (race, figures) in PEOPLES.items():
        if asked and name not in asked:
            continue
        make(ktx, work, name, race, figures, preview)


def make(ktx, work, people, race, figures, preview):
    folder = OUT / people
    folder.mkdir(parents=True, exist_ok=True)
    hairs = sorted(HAIRS[n] for n in HAIR_LAYERS) + [BEARD, BROWS]
    fabrics = [*FABRICS, FOURTH.get(people, FURRY)]
    pages = [page_of(work / f"dl/{n}_Diffuse.png", None if n == "thatch_roof_angled" else 150) for n in fabrics]
    pages += [grow(page_of(hair_texture(work, h), 135)) for h in hairs]
    first_skin = len(pages)
    meshes, moves = [], []
    for i, spec in enumerate(figures):
        print(spec[0], flush=True)
        body = Body(work, spec, race)
        layer = first_skin + i
        parts, _ = dress(body, spec)
        bare, page = skin(body, spec, layer)
        eye_strip(page, (62, 42, 28) if people == "desert" else [(74, 52, 34), (70, 86, 98), (88, 78, 50)][i % 3])
        pages.append(page.convert("RGBA"))
        parts += [bare, *eyes(body, layer)]
        if not {"cap", "veil", "kerchief"} & set(spec[9].split()):
            parts.append(body.add(HAIRS[spec[7]], "Hair", len(fabrics) + hairs.index(HAIRS[spec[7]]), HAIR))
        parts.append(body.add(BROWS, "Eyebrows", len(fabrics) + hairs.index(BROWS), HAIR))
        if spec[8]:
            parts.append(body.add(BEARD, "Clothes", len(fabrics) + hairs.index(BEARD), HAIR))
        boots = body.add(BOOT.format("male" if spec[1] else "female"), "Clothes", LEATHER, BOOTS)
        boots.uv *= 2
        parts.append(boots)
        ground = min(p.at[:, 2].min() for p in parts)
        for p in parts:
            p.at[:, 2] -= ground
        turn = lambda a: np.stack([-a[..., 0], a[..., 2], a[..., 1]], -1)
        joint = turn(body.joint - [0, 0, ground])
        tip = {s: turn(body.tip[s] - [0, 0, ground]) for s in "lr"}
        total = sum(len(p.triangles()) for p in parts)
        levels = []
        for want in LEVELS:
            share = want / total
            # Faces, hair and hands lose detail later than cloth.
            some = [reduced(p, min(1, share * (1.5 if p.layer >= len(fabrics) else .85))) for p in parts]
            if want < 1000:
                some = [p for p in some if len(p.triangles()) > 8]
            levels.append(pack(some))
        print("  height %.2f, triangles %s of %d" % (max(p.at[:, 2].max() for p in parts), [len(t) for _, t in levels], total), flush=True)
        meshes.append(levels)
        moves.append(motions(joint, tip))
    with open(folder / "figures.bin", "wb") as out:
        out.write(b"KFIG" + struct.pack("<5I", len(meshes), len(LEVELS), len(BONES) + 1, len(CLIPS), FRAMES))
        for levels in meshes:
            for v, t in levels:
                write_mesh(out, v, t)
        things = props()
        out.write(struct.pack("<I", len(things)))
        for v, t in things:
            write_mesh(out, v, t)
    moves = np.array(moves)
    moves.astype("<f2").tofile(folder / "motions.bin")
    np.savez(work / "last.npz", moves=moves)
    for i, p in enumerate(pages):
        p.save(work / f"page_{i:02}.png")
    if not preview:
        ktx_array(ktx, pages, folder / "people_colour.ktx2", True)
        normals = [page_of(work / f"dl/{n}_nor_gl.png") for n in fabrics]
        ktx_array(ktx, normals, folder / "people_normal.ktx2", False)
    print("layers", len(pages), "figures.bin", (folder / "figures.bin").stat().st_size, "motions", moves.shape)


if __name__ == "__main__":
    main()
