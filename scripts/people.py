#!/usr/bin/env python3
"""Make the residents: bodies, faces, hair and clothes of about 1750, in four levels of detail.

    VENV_PYTHON scripts/people.py KTX_BINARY WORK_DIR [preview] [PEOPLE...]

Needs a Python with `bpy` 5.0 (Blender as a module), numpy, scipy and Pillow, plus curl and `ktx` 4.3.
The game needs none of it: the files written to crates/kepler-view/assets/people are committed. Hung
cloth is kept in WORK_DIR, so that a second run only does what has changed.

Bodies, skins, brows, lashes and boots are MakeHuman assets, CC0 (static.makehumancommunity.org), fitted
by its Blender add-on MPFB, which is a tool here and not shipped. Fabrics are Poly Haven scans, CC0. The
clothes, the hair and the strands on it are made by this script and the people_*.py beside it.
**Only what shows is kept: there is no skin under the clothes in any file, and no picture is made of a
figure without them.**

figures.bin, little endian: magic "KFG3", u32 figures, u32 levels, u32 bones. Per figure: f32 joints
[bones][3], f32 fingertips of the left and right hand [2][3], f32 size of head and hands against the
grown man's, f32 height, u32 the pieces it has (bits, see PIECES); then per level a mesh: u32 vertices, u32
indices, the vertices (see VERTEX), and the indices as u16, or u32 above 65535 vertices. Then u32 props
and a mesh for each. The mesh is in the pose the bones rest in: standing.
shapes.bin: magic "KSHP", u32 heads, u32 head shapes, u32 hands, u32 hand shapes; then for every vertex
and shape 3 x u32: place x | y, place z | 0 as snorm16 of SHAPE_M, normal as snorm8. A vertex's `src` is its
number there, from 1; 0 keeps still.
Units are metres; x is the figure's right, y up, and it faces -z.
"""
import json, math, os, struct, subprocess, sys, zipfile
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import people_cloth, people_hair, people_layers, people_skin
from people_body import *

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "crates/kepler-view/assets/people"
PACKS = "https://files.makehumancommunity.org/asset_packs/{0}/{0}_cc0.zip"
MPFB = ("https://extensions.blender.org/download/sha256:c075b3e9b94b8e5556a5f03f4653602d02ea306de081"
        "26e8f55ed6dee28a2dad/add-on-mpfb-v2.0.18.zip")
# Triangles of a figure with everything it could wear; it never wears all of it.
LEVELS = [58000, 12000, 2700, 620]
AT_M = (-1.2, 3.6)
SHAPE_M = .13
DEEP_M = people_layers.DEEP_M
VERTEX = np.dtype([("at", "<u2", 3), ("src", "<u2"), ("normal", "<i2", 2), ("uv", "<f4", 2),
                   ("what", "u1", 3), ("look", "u1", 5), ("bones", "u1", 4), ("weights", "u1", 4)])

# Scans for the layers of cloth, in their order; the last is knitted by `knitted`.
FABRICS = ["rough_linen", "caban", "brown_leather", "thatch_roof_angled", "curly_teddy_natural"]
SYS = "makehuman_system_assets/"
BROWS = [SYS + f"eyebrows/{n}/{n}.mhclo" for n in ("eyebrow012", "eyebrow001")]
LASHES = SYS + "eyelashes/eyelashes01/eyelashes01.mhclo"
BOOT = "shoes01/clothes/toigo_ankle_boots_{0}/toigo_ankle_boots_{0}.mhclo"

# Pages of skin: young, middle-aged and old men, then women; a scan, or two and the share of the
# second, then a tone. figures/faces.rs has the same order.
CAUCASIAN = ["young_caucasian_male", "middleage_caucasian_male", "old_caucasian_male",
             "young_caucasian_female", "middleage_caucasian_female", "old_caucasian_female"]
SKINS = {
    "fair": CAUCASIAN,
    "brown": [f"{n}+{n.replace('caucasian', 'african')}:.50" for n in CAUCASIAN],
}


def figure(sex, age, height, weight, muscle, forearm, hair, whiskers=()):
    return dict(sex=sex, age=age, height=height, weight=weight, muscle=muscle, forearm=forearm, hair=hair, whiskers=whiskers)


ALL_BEARDS = ("beard_short", "beard_long", "moustache")
# Man, woman, old man, old woman, boy, girl: figures/mod.rs has the same order. What they can wear is cut
# in people_cloth.py; two heads of hair each.
PEOPLES = {
    "valley": ("fair", {"caucasian": 1.0, "asian": 0.0, "african": 0.0}, [
        figure(1, .50, .50, .46, .60, .84, ("queue:a", "collar:b"), ALL_BEARDS),
        figure(0, .46, .50, .48, .50, .50, ("bun:a", "braid:b")),
        figure(1, .86, .46, .45, .38, .84, ("bald:a", "collar:b"), ALL_BEARDS),
        figure(0, .86, .42, .54, .38, .50, ("bun:a", "crown_braid:b")),
        figure(1, .19, .50, .45, .50, .84, ("cropped:a", "collar:b")),
        figure(0, .19, .50, .45, .50, .50, ("two_braids:a", "bob:b")),
    ]),
    # An oasis at the edge of the Sahara: long loose robes, heads wrapped against sun and sand.
    "desert": ("brown", {"caucasian": .5, "asian": 0.0, "african": .5}, [
        figure(1, .50, .51, .41, .60, .78, ("cropped:a", "curls:b"), ALL_BEARDS),
        figure(0, .46, .50, .46, .50, .78, ("bun:a", "braid:b")),
        figure(1, .86, .46, .40, .36, .78, ("bald:a", "cropped:b"), ALL_BEARDS),
        figure(0, .86, .42, .50, .36, .78, ("bun:a", "braid:b")),
        figure(1, .19, .50, .42, .50, .78, ("cropped:a", "curls:b")),
        figure(0, .19, .50, .42, .50, .78, ("two_braids:a", "curls:b")),
    ]),
    # A clearing in the northern forest: white linen with woven bands, sheepskin, fur.
    "woods": ("fair", {"caucasian": 1.0, "asian": 0.0, "african": 0.0}, [
        figure(1, .50, .53, .50, .64, .84, ("collar:a", "cropped:b"), ALL_BEARDS),
        figure(0, .46, .51, .50, .50, .84, ("braid:a", "crown_braid:b")),
        figure(1, .86, .47, .46, .38, .84, ("bald:a", "collar:b"), ALL_BEARDS),
        figure(0, .86, .42, .55, .38, .84, ("bun:a", "crown_braid:b")),
        figure(1, .19, .50, .45, .50, .84, ("bob:a", "cropped:b")),
        figure(0, .19, .50, .45, .50, .84, ("two_braids:a", "braid:b")),
    ]),
    # Herders and fishers below bare fells: thick belted wool, bright bands, fur about the head.
    "snow": ("fair", {"caucasian": .75, "asian": .25, "african": 0.0}, [
        figure(1, .50, .45, .53, .64, .90, ("collar:a", "cropped:b"), ALL_BEARDS),
        figure(0, .46, .45, .54, .50, .90, ("braid:a", "bun:b")),
        figure(1, .86, .43, .50, .38, .90, ("bald:a", "collar:b"), ALL_BEARDS),
        figure(0, .86, .39, .56, .38, .90, ("bun:a", "braid:b")),
        figure(1, .19, .48, .50, .50, .90, ("cropped:a", "bob:b")),
        figure(0, .19, .48, .50, .50, .90, ("two_braids:a", "braid:b")),
    ]),
}


def curl(url, to):
    if not Path(to).exists():
        subprocess.run(["curl", "-sfL", "--retry", "4", "-A", "asset-fetch/1.0", "-o", str(to), url], check=True)


def fetch(work):
    (work / "dl").mkdir(parents=True, exist_ok=True)
    for pack in ["makehuman_system_assets", "shoes01"]:
        if not (work / f"packs/{pack}").exists():
            curl(PACKS.format(pack), work / f"dl/{pack}.zip")
            zipfile.ZipFile(work / f"dl/{pack}.zip").extractall(work / f"packs/{pack}")
    addon = work / "user/extensions/user_default/mpfb"
    if not addon.exists():
        curl(MPFB, work / "dl/mpfb.zip")
        zipfile.ZipFile(work / "dl/mpfb.zip").extractall(addon)
    for name in FABRICS:
        api = work / f"dl/{name}.json"
        curl(f"https://api.polyhaven.com/files/{name}", api)
        files = json.loads(api.read_text())
        for key in ["Diffuse", "nor_gl"]:
            curl(files[key]["1k"]["png"]["url"], work / f"dl/{name}_{key}.png")


# ---------------------------------------------------------------- levels of detail

def reduced(part, tris):
    """One part with about `tris` triangles; what its vertices carry is that of the nearest before."""
    import bpy
    from scipy.spatial import cKDTree
    old = part.triangles()
    if tris >= len(old) * .95 or len(old) < 12:
        return part
    me = bpy.data.meshes.new("p")
    me.from_pydata(part.at.tolist(), [], old.tolist())
    ob = bpy.data.objects.new("p", me)
    bpy.context.scene.collection.objects.link(ob)
    # Weld seams first, or decimation tears them open.
    weld = ob.modifiers.new("w", "WELD")
    weld.merge_threshold = 1e-5
    mod = ob.modifiers.new("d", "DECIMATE")
    mod.ratio = tris / len(old)
    done = ob.evaluated_get(bpy.context.evaluated_depsgraph_get())
    out = done.to_mesh()
    at = np.array([v.co for v in out.vertices]).reshape(-1, 3)
    tri = np.array([tuple(p.vertices) for p in out.polygons], int).reshape(-1, 3)
    done.to_mesh_clear()
    bpy.data.objects.remove(ob)
    bpy.data.meshes.remove(me)
    if not len(tri):
        return part
    # Every corner takes the place on the cloth of an old vertex near it, on the same side of a seam
    # as the middle of its face.
    middle = cKDTree(part.at[old].mean(1)).query(at[tri].mean(1))[1]
    home = part.uv[old[middle]].mean(1)
    far, near = cKDTree(part.at).query(at[tri], k=min(12, len(part.at)))
    off = np.linalg.norm(part.uv[near] - home[:, None, None], axis=3)
    beyond = off > off.min(2, keepdims=True) + .6
    pick = np.argmin(far + 9.0 * beyond, 2)
    corner = np.take_along_axis(near, pick[:, :, None], 2)[:, :, 0]
    ids, order, uv, faces = {}, [], [], []
    place = [tuple(q) for q in np.round(part.uv, 4).tolist()]
    for f, g in zip(tri.tolist(), corner.tolist()):
        for v, c in zip(f, g):
            t = place[c]
            if (v, t) not in ids:
                ids[v, t] = len(order)
                order.append(v); uv.append(t)
        faces.append(tuple(ids[v, place[c]] for v, c in zip(f, g)))
    whole = part.normals()
    # The nearest that also looks the same way: the two sides of a hem are close to each other.
    new = Part(at[order], faces, np.zeros((len(order), len(BONES))), np.array(uv), part.layer, part.tint, part.piece)
    own = new.normals()
    d, near = cKDTree(part.at).query(new.at, k=min(8, len(part.at)))
    same = np.einsum("vkj,vj->vk", whole[near], own)
    i = near[np.arange(len(near)), np.argmin(d + .02 * (same < .1), 1)]
    result = part.like(new.at, faces, i)
    result.uv, result.normal = new.uv, whole[i]
    return result


def shaded(parts):
    """How much of the sky each vertex sees past the clothes that are always there and its own piece."""
    from mathutils import Vector
    from mathutils.bvhtree import BVHTree
    rng = np.random.default_rng(1)
    a, z = rng.uniform(0, 2 * math.pi, 26), np.sqrt((np.arange(26) + .5) / 26)
    rays = np.stack([np.sqrt(1 - z ** 2) * np.cos(a), np.sqrt(1 - z ** 2) * np.sin(a), z], 1)
    solid = [p for p in parts if p.layer not in (HAIR_CARD, FRINGE, EYE)]
    trees = {}
    for p in parts:
        if p.layer in (HAIR_CARD, FRINGE):
            continue
        if p.piece not in trees:
            at, faces = joined([q for q in solid if q.piece in ("always", p.piece)])
            trees[p.piece] = BVHTree.FromPolygons(at.tolist(), [list(map(int, f)) for f in faces])
        n = p.normals()
        side = np.cross(n, np.where(np.abs(n[:, :1]) < .7, [[1.0, 0, 0]], [[0, 1.0, 0]]))
        side /= np.maximum(np.linalg.norm(side, axis=1, keepdims=True), 1e-9)
        up = np.cross(n, side)
        seen = np.zeros(len(p.at))
        tree = trees[p.piece]
        for v in range(len(p.at)):
            ways = rays[:, :1] * side[v] + rays[:, 1:2] * up[v] + rays[:, 2:] * n[v]
            start = Vector(p.at[v] + n[v] * .003)
            for w in ways:
                hit = tree.ray_cast(start, Vector(w), .22)
                seen[v] += 1 if hit[0] is None else min(hit[3] / .22, 1) ** .7 * .8
        p.shade = p.shade * (.18 + .82 * np.clip(seen / len(rays) * 1.12, 0, 1))


def what_of(layer, tint, piece, tier, hidden):
    """All that a vertex is, in 24 bits."""
    return layer | tint << 4 | piece << 8 | tier << 13 | hidden << 17


def octahedral(d):
    n = d / np.maximum(np.abs(d).sum(1, keepdims=True), 1e-9)
    flip = (1 - np.abs(n[:, [1, 0]])) * np.where(n[:, :2] >= 0, 1, -1)
    return np.where(n[:, 2:] >= 0, n[:, :2], flip)


def pack_rows(at, normal, uv, what, look, bones, weights, src, shift):
    v = np.zeros(len(at), VERTEX)
    v["at"] = np.clip(np.round((at - AT_M[0]) / AT_M[1] * 65535), 0, 65535)
    v["normal"] = np.round(octahedral(normal) * 32767)
    v["uv"], v["src"], v["bones"], v["weights"] = uv, src, bones, weights
    # Cloth has no place in shapes.bin; there the shader reads which way it is moved under other cloth.
    cloth = (what & 15) < SKIN
    eight = np.round(octahedral(np.where(np.abs(shift).sum(1, keepdims=True) > 1e-6, shift, [0, 1.0, 0])) * 127 + 127).astype(int)
    v["src"] = np.where(cloth, eight[:, 0] + 256 * eight[:, 1], v["src"])
    v["what"] = np.stack([what >> s & 255 for s in (0, 8, 16)], 1)
    v["look"] = np.clip(np.round(look), 0, 255)
    return v


def pack(parts, number):
    """One mesh. `number` turns a body vertex into its place in shapes.bin."""
    rows, tris, base = [], [], 0
    for p in parts:
        p, hidden = people_layers.apart(p)
        n = len(p.at)
        tier = np.zeros(n, int) + (p.tier if p.tier is not None else 0)
        if p.layer == SKIN:
            # At the wrist hands come out of the sleeve.
            tier = np.round(BELT * np.clip(p.weights[:, [B["hand_l"], B["hand_r"]]].sum(1) * 2 - 1, 0, 1)).astype(int)
        rows.append((p.at, p.normals(), p.uv, what_of(p.layer, p.tint, PIECE[p.piece], tier, hidden),
                     np.stack([p.shade * 255, p.hang * 255, p.wear * 255, p.under, np.linalg.norm(p.shift, axis=1) / DEEP_M * 255], 1), p.weights,
                     np.where(p.src >= 0, number[p.src], 0), p.shift))
        tris.append(p.triangles() + base)
        base += n
    at, normal, uv, what, look, weights, src, shift = (np.concatenate(c) for c in zip(*rows))
    best = np.argsort(-weights, axis=1)[:, :4]
    w = np.take_along_axis(weights, best, 1)
    q = np.round(w / w.sum(1, keepdims=True) * 255).astype(int)
    q[:, 0] += 255 - q.sum(1)
    return pack_rows(game(at), game(normal), uv, what, look, best, q, src, game(shift)), np.vstack(tris)


def write_mesh(out, v, tris):
    out.write(struct.pack("<II", len(v), tris.size))
    out.write(v.tobytes())
    out.write(tris.astype("<u2" if len(v) <= 65535 else "<u4").tobytes())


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


def prop(pieces, tier=IN_FRONT):
    """A thing in its own frame, moved by the last bone."""
    rows, tris = [], []
    for at, uv, faces, layer, tint in pieces:
        at = np.array(at)
        base = len(rows)
        for f in faces:
            n = np.cross(at[f[1]] - at[f[0]], at[f[2]] - at[f[0]])
            n = n / max(np.linalg.norm(n), 1e-9)
            start = len(rows)
            rows += [(at[v], n, uv[v], what_of(layer, tint, 0, tier, 0)) for v in f]
            tris += [(start, start + i, start + i + 1) for i in range(1, len(f) - 1)]
    at, normal, uv, what = (np.array(c) for c in zip(*rows))
    return pack_rows(at, normal, uv, what, np.tile([230, 0, 128, 0, 0], (len(at), 1)), np.tile([len(BONES), 0, 0, 0], (len(at), 1)), np.tile([255, 0, 0, 0], (len(at), 1)),
                     np.zeros(len(at), int), np.zeros((len(at), 3))), np.array(tris, int)


def bowl(rings, sides, layer, tint):
    """(radius, height) rings from the inside of the floor up, over the rim and down outside."""
    at, uv, faces = [], [], []
    for i, (r, y) in enumerate(rings):
        for k in range(sides + 1):
            t = 2 * math.pi * k / sides
            at.append((r * math.cos(t), y, r * math.sin(t)))
            uv.append((k / sides * 2.4, i * .16))
    n = sides + 1
    for i in range(len(rings) - 1):
        faces += [(i * n + k, i * n + k + 1, (i + 1) * n + k + 1, (i + 1) * n + k) for k in range(sides)]
    return at, uv, faces, layer, tint


def props():
    """Held where the shaft passes the right hand, blade along -z at the upper end; the stool on the ground;
    the staff from where it stands, the basket about the middle between the hands."""
    hoe = [stick((0, -.25, 0), (0, 1.15, 0), .016, LEATHER, WOOD), slab((-.08, 1.08, -.20), (.08, 1.10, .02), LEATHER, IRON)]
    axe = [stick((0, -.10, 0), (0, .72, 0), .017, LEATHER, WOOD), slab((-.016, .60, -.17), (.016, .72, .04), LEATHER, IRON)]
    hammer = [stick((0, -.08, 0), (0, .30, 0), .014, LEATHER, WOOD), slab((-.022, .27, -.075), (.022, .32, .065), LEATHER, IRON)]
    stool = [slab((-.20, .37, -.17), (.20, .41, .17), LEATHER, WOOD)]
    stool += [stick((x * .15, .38, z * .12), (x * .19, 0, z * .16), .018, LEATHER, WOOD) for x in (-1, 1) for z in (-1, 1)]
    staff = [stick((0, 0, 0), (.02, .80, 0), .013, LEATHER, WOOD), stick((.02, .80, 0), (0, 1.62, .01), .014, LEATHER, WOOD)]
    # The line hangs straight down from a rod held at about 30 degrees.
    rod = [stick((0, -.35, 0), (0, 1.1, 0), .011, LEATHER, WOOD), stick((0, 1.1, 0), (0, 2.7, -.05), .006, LEATHER, WOOD),
           stick((0, 2.7, -.05), (0, 2.7 - .479 * 2, -.05 - .878 * 2), .0012, LEATHER, WHITE)]
    basket = [bowl([(.02, -.05), (.165, -.05), (.185, .03), (.20, .045), (.205, .03), (.19, -.07), (.15, -.17), (.02, -.175)], 20, STRAW, AS_IS)]
    return [prop(p, 0 if p is stool else IN_FRONT) for p in (hoe, axe, hammer, stool, staff, rod, basket)]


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
    out.parent.mkdir(parents=True, exist_ok=True)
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



def knitted(size=1024):
    """Knitting, which Poly Haven has no scan of: rows of stitches, as colour and as normals."""
    from PIL import Image
    y, x = np.mgrid[0:size, 0:size] / size
    many = 16
    u, v = x * many, y * many * 1.25
    v = np.round(many * 1.25) / (many * 1.25) * v
    side = np.abs((u % 1) - .5) * 2
    lean = (v + .55 * side) % 1
    leg = np.clip(1 - np.abs(side - .5) / .48, 0, 1) ** .6
    h = leg * (.55 + .45 * np.sin(math.pi * np.clip(lean, 0, 1)) ** .7)
    rng = np.random.default_rng(2)
    fuzz = rng.random((size, size))
    fuzz = (fuzz + np.roll(fuzz, 1, 0) + np.roll(fuzz, 1, 1) + np.roll(fuzz, 2, 0)) / 4
    grey = np.clip(150 * (.55 + .50 * h) + 46 * (fuzz - .5), 0, 255)
    dy, dx = np.gradient(h)
    n = np.stack([-dx * 14, -dy * 14, np.ones_like(h)], -1)
    n /= np.linalg.norm(n, axis=-1, keepdims=True)
    full = np.full_like(grey, 255)
    colour = Image.fromarray(np.stack([grey] * 3 + [full], -1).astype("uint8"), "RGBA")
    normal = Image.fromarray(np.dstack([(n * .5 + .5) * 255, full]).astype("uint8"), "RGBA")
    return colour, normal


def texture_of(work, asset, key="diffuseTexture"):
    folder = (work / "packs" / asset).parent
    for mat in sorted(folder.glob("*.mhmat")):
        for line in mat.read_text(errors="replace").splitlines():
            if line.startswith(key):
                return folder / line.split(None, 1)[1].strip()
    raise SystemExit(f"no texture for {asset}")


def fringe_page(work):
    """Brows and lashes on one page: two brows above each other on the left, the lashes on the right."""
    from PIL import Image
    page = np.zeros((1024, 1024, 4))
    for asset, (x, y, w, h) in zip([*BROWS, LASHES], FRINGE_AT):
        im = Image.open(texture_of(work, asset)).convert("RGBA").resize((w, h), Image.LANCZOS)
        a = np.asarray(im, float)
        lum = a[..., :3] @ [.3, .59, .11] / 255
        own = np.random.default_rng(1).random((h, w))
        page[y:y + h, x:x + w] = np.stack([np.clip(.55 + lum, 0, 1), own, np.full((h, w), .7), a[..., 3] / 255], -1) * 255
    return Image.fromarray(page.astype("uint8"), "RGBA")


FRINGE_AT = [(0, 0, 512, 512), (0, 512, 512, 512), (512, 0, 512, 512)]


def fringe(body, asset, at, tint):
    p = body.add(asset, "Eyebrows" if "brow" in asset else "Eyelashes", FRINGE, tint)
    x, y, w, h = at
    p.uv = (np.clip(p.uv, 0, 1) * [w, h] + [x, y]) / 1024
    from scipy.spatial import cKDTree
    show = np.nonzero(body.groups["body"] & body.is_in("head"))[0]
    p.src = show[cKDTree(body.at[show]).query(p.at)[1]]
    # A hair's breadth off the skin.
    p.at[:, 1] -= .0008
    return p


# ---------------------------------------------------------------- all together

def make_shapes(body):
    """shapes.bin, and the number of each body vertex in it. The two eyes move as wholes and come last
    among the heads."""
    rows = shapes(body)
    number = np.zeros(len(body.at) + 2, int)
    (heads, h_move, h_turn), (hands, g_move, g_turn) = rows
    eye = [body.groups[f"helper-{s}-eye"][heads] for s in "lr"]
    h_move = np.concatenate([h_move, np.stack([h_move[:, e].mean(1) for e in eye], 1)], 1)
    h_turn = np.concatenate([h_turn, np.zeros((len(h_turn), 2, 3))], 1)
    number[heads] = 1 + np.arange(len(heads))
    number[len(body.at):] = 1 + len(heads) + np.arange(2)
    number[hands] = 3 + len(heads) + np.arange(len(hands))
    out = [b"KSHP" + struct.pack("<4I", len(heads) + 2, len(SHAPES), len(hands), len(HAND_SHAPES))]
    for move, turn in ((h_move, h_turn), (g_move, g_turn)):
        move, turn = game(move).transpose(1, 0, 2), game(turn).transpose(1, 0, 2)
        words = np.zeros((*move.shape[:2], 12), "u1")
        words[..., :6] = np.clip(np.round(move / SHAPE_M * 32767), -32767, 32767).astype("<i2").view("u1").reshape(*move.shape[:2], 6)
        words[..., 8:11] = np.clip(np.round(turn * 127), -127, 127).astype("i1").view("u1")
        out.append(words.tobytes())
    return b"".join(out), number


def coarser(parts, hair, shells, share, air, more):
    """The parts of a level with this share of the triangles of the close one."""
    size = lambda p: len(p.triangles())
    far, some = share < .1, []
    for p in parts:
        n = size(p)
        if p.layer in (FRINGE, EYE) and share < .05 or p.piece == "always" and p.layer == PLAIN:
            continue
        if n < 40 and share < .1 and p.piece != "always":
            continue
        if air == people_layers.FAR_AIR_M and p.tier == SHELL and np.ptp(p.at[:, 2]) < .08:
            # Cuffs and buttons are less than a pixel; the legs need the triangles.
            continue
        below = p.tier in (HOSE, BREECHES, SKIRT) and p.layer < SKIN
        keep = 1.9 if p.layer == SKIN else 1.8 * more if below and far else more
        some.append(reduced(p, max(n * share * keep, 16 if below else 10)))
    for p in hair:
        tail = p.piece.startswith("tail") or p.layer != HAIR_CARD
        if not far:
            # Every third strip, wider.
            some.append(thinned(p, 3) if len(p.faces) > 400 else reduced(p, size(p) * .4))
        elif tail or p.piece.startswith(("beard", "moustache")):
            some.append(reduced(p, max(size(p) * share * .8, 8)))
    if far:
        some += [reduced(s, max(size(s) * (.30 if share > .03 else .10), 12)) for s in shells]
    return some


def make_figure(work, spec, race, layout, number, grown, models):
    """`models` are the valley's grown man and woman, on whom the clothes of all lands are hung."""
    body = Body(work, spec, race)
    scalp, beard = people_skin.masks(body, work)
    model = models[spec["sex"]]
    key = spec["land"], spec["sex"]
    if key not in models:
        models[key] = people_cloth.dress(model, work / "hung", spec["land"])
    clothes = people_cloth.carried(models[key], model, body)
    skin = people_skin.skin(body, layout, spec["forearm"])
    head = skin.src
    of_hand = body.is_in("hand", "lowerarm")[head]
    # Head and hands apart, so that hands can be coarser.
    split_ = lambda m: skin.keep([f for f in skin.faces if all(m[v] for v in f)])
    face, hands = split_(~of_hand), split_(of_hand)
    eyes = people_skin.eyes(body)
    for i, e in enumerate(eyes):
        e.src[:] = len(body.at) + i
    man = spec["sex"] == 1
    small = [fringe(body, BROWS[0 if man else 1], FRINGE_AT[0 if man else 1], HAIR), fringe(body, LASHES, FRINGE_AT[2], BOOTS)]
    barber = people_hair.Barber(body, scalp, beard, face)
    hair, shells = [], []
    for name in spec["hair"]:
        hair += barber.tufts(name)
        suffix, off = name.split(":")[1], .012 if name.startswith(("cropped", "bald")) else .016
        shells += [barber.shell(hair, f"{where}_{suffix}", off) for where in ("crown", "rim") if not (name.startswith("bald") and where == "crown")]
    for w in spec["whiskers"]:
        hair.append(barber.whiskers(w))
    boots = body.add(BOOT.format("male" if man else "female"), "Clothes", LEATHER, BOOTS)
    boots.uv = boots.uv * 2
    boots.wear = np.clip(1 - (boots.at[:, 2] - boots.at[:, 2].min()) / .05, 0, 1)
    boots.tier, boots.swings = BREECHES, True
    fixed = [face, hands, *eyes, people_skin.teeth(body), boots]
    ground = min(p.at[:, 2].min() for p in [boots])
    shells = [s for s in shells if s is not None]
    for p in hair:
        p.tier = IN_FRONT if p.piece.startswith(("tail", "beard")) else BREECHES
    everything = [*clothes, *fixed, *small, *hair, *shells]
    for p in everything:
        p.at[:, 2] -= ground
    size = lambda p: len(p.triangles())
    # What is on the head is looked at first: it stays as it was made.
    on_head = lambda p: p.weights[:, B["head"]].mean() > .8 and size(p) < 4000
    heavy = sum(size(p) for p in clothes if not on_head(p))
    # The close level: hands and face as they are, hair in strips, and cloth takes the rest.
    of = {id(hands): .55, id(boots): .40}
    whole = [reduced(p, size(p) * of.get(id(p), 1)) for p in [*fixed, *small]]
    spare = LEVELS[0] - sum(map(size, [*whole, *hair, *filter(on_head, clothes)]))
    first = [p if on_head(p) else reduced(p, max(size(p) * spare / heavy, 60)) for p in clothes]
    middle = people_layers.Middle(body, ground)
    close = people_layers.settle(first + whole + hair, middle)
    shaded(close)
    if people_layers.bare(close, middle):
        raise SystemExit(f"bare at {people_layers.bare(close, middle)}")
    levels = [close]
    for want, air in zip(LEVELS[1:], (.006, .012, people_layers.FAR_AIR_M)):
        # Few triangles may leave a gap in what is always worn: then it gets more.
        for more in (1, 1.4, 2, 3):
            level = people_layers.settle(coarser(first + whole, hair, shells, want / LEVELS[0], air, more), middle, air)
            if not people_layers.bare(level, middle):
                break
        else:
            raise SystemExit(f"bare at {people_layers.bare(level, middle)}")
        levels.append(level)
    pieces = 0
    for p in close:
        pieces |= 1 << PIECE[p.piece]
    joint = game(body.joint - [0, 0, ground])
    tip = np.array([game(body.tip[s] - [0, 0, ground]) for s in "lr"])
    head_m = body.crown[2] - body.joint[B["head"]][2]
    hand_m = np.linalg.norm(body.tip["l"] - body.joint[B["hand_l"]])
    grown = grown or (head_m, hand_m)
    meshes = [pack(level, number) for level in levels]
    print("  %.2f m, triangles %s, pieces %s" % (body.crown[2] - ground, [len(t) for _, t in meshes],
                                               " ".join(n for i, n in enumerate(PIECES) if pieces >> i & 1)), flush=True)
    header = joint.astype("<f4").tobytes() + tip.astype("<f4").tobytes() + struct.pack(
        "<3fI", head_m / grown[0], hand_m / grown[1], body.crown[2] - ground, pieces)
    return header, meshes, grown, (skin, scalp, beard)


def thinned(part, every):
    """Only every so-manieth strip of hair, and that wider."""
    faces = part.faces
    # Strips are runs of faces that share vertices.
    strip, now, last = [], -1, None
    for f in faces:
        if last is None or not set(f) & set(last):
            now += 1
        strip.append(now)
        last = f
    keep = [f for f, s in zip(faces, strip) if s % every == 0]
    out = part.keep(keep)
    for f in {tuple(sorted(f)) for f in out.faces}:
        pass
    # Vertices come in pairs across the strip.
    pairs = out.at.reshape(-1, 2, 3) if len(out.at) % 2 == 0 else None
    if pairs is not None:
        mid = pairs.mean(1, keepdims=True)
        out.at = (mid + (pairs - mid) * every ** .8).reshape(-1, 3)
    return out


def main():
    ktx, work = os.path.abspath(sys.argv[1]), Path(sys.argv[2]).resolve()
    preview = "preview" in sys.argv
    fetch(work)
    start_blender(work)
    asked = [a for a in sys.argv[3:] if a in PEOPLES]
    # Shapes and the layout of the page are those of the valley's man, for all.
    family, race, figures = PEOPLES["valley"]
    models = {s["sex"]: Body(work, dict(s, land="valley"), race) for s in figures[1::-1]}
    model = models[1]
    data, number = make_shapes(model)
    (OUT / "shapes.bin").write_bytes(data)
    layout = people_skin.Layout(model)
    print("shapes.bin", round(len(data) / 1e6, 2), "MB", flush=True)
    faces = {}
    for name, (family, race, figures) in PEOPLES.items():
        if asked and name not in asked:
            continue
        grown, rows = None, []
        for i, spec in enumerate(figures):
            print(name, i, flush=True)
            header, meshes, grown, face = make_figure(work, dict(spec, land=name), race, layout, number, grown, models)
            rows.append((header, meshes))
            faces.setdefault(spec["sex"], face)
        folder = OUT / name
        folder.mkdir(parents=True, exist_ok=True)
        with open(folder / "figures.bin", "wb") as out:
            out.write(b"KFG3" + struct.pack("<3I", len(rows), len(LEVELS), len(BONES)))
            for header, meshes in rows:
                out.write(header)
                for v, t in meshes:
                    write_mesh(out, v, t)
            things = props()
            out.write(struct.pack("<I", len(things)))
            for v, t in things:
                write_mesh(out, v, t)
        print(name, "figures.bin", round((folder / "figures.bin").stat().st_size / 1e6, 1), "MB", flush=True)
    if not preview:
        pictures(ktx, work, layout, faces)


def pictures(ktx, work, layout, faces):
    from PIL import Image
    growth = {sex: [people_skin.on_page(part, m) for m in (scalp, beard)] for sex, (part, scalp, beard) in faces.items()}
    for family, scans in SKINS.items():
        colour, normal = [], []
        for i, scan in enumerate(scans):
            sex = 1 if i < 3 else 0
            page = people_skin.scan_page(work, layout, scan)
            colour.append(page.convert("RGBA"))
            normal.append(people_skin.relief(page, *growth[sex]))
        ktx_array(ktx, colour, OUT / f"skin_{family}_colour.ktx2", True)
        ktx_array(ktx, normal, OUT / f"skin_{family}_relief.ktx2", False)
    knit = knitted()
    cloth = [page_of(work / f"dl/{n}_Diffuse.png", None if n == "thatch_roof_angled" else 150) for n in FABRICS]
    ktx_array(ktx, [*cloth, knit[0]], OUT / "cloth_colour.ktx2", True)
    ktx_array(ktx, [*[page_of(work / f"dl/{n}_nor_gl.png") for n in FABRICS], knit[1]], OUT / "cloth_normal.ktx2", False)
    ktx_array(ktx, [people_hair.strand_page(), fringe_page(work)], OUT / "hair_strands.ktx2", False)


if __name__ == "__main__":
    main()
