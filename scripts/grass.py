#!/usr/bin/env python3
"""Photograph CC0 plant models from Poly Haven into the atlas of grass cards.

    python3 scripts/grass.py KTX_BINARY [PREVIEW.png]

Needs curl, numpy, Pillow and `ktx` 4.3 from Khronos (KTX-Software). The game
needs none of them: crates/kepler-view/assets/grass/tufts.ktx2 is committed.
Each tile is a few plants seen from the side by a small point-splatting
renderer: colour from the scan, alpha from its leaf mask. Mipmaps are made here
so that leaves do not thin out with distance.
"""
import json, os, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np
from PIL import Image

OUT = Path(__file__).resolve().parent.parent / "crates/kepler-view/assets/grass"
TILE = 512
ACROSS = 4
SUPER = 2
# The cutoff of the material; mips keep the share of texels above it.
CUTOFF = 0.5
BANDS = 8
# Looking slightly down, as the camera mostly does.
TILT = np.radians(12.0)


def scatter(seed, names, count, spread, size=(0.85, 1.15)):
    """`count` plants of `names` strewn over a strip `spread` metres wide."""
    rng = np.random.default_rng(seed)
    out = []
    for i in range(count):
        x = (i + 0.5 + rng.uniform(-0.4, 0.4)) / count * spread - spread / 2
        out.append((names[i % len(names)], x, rng.uniform(-0.3, 0.3) * spread,
                    rng.uniform(0, 2 * np.pi), rng.uniform(*size)))
    return out


GM1, GM2 = "grass_medium_01", "grass_medium_02"
def g1(n): return (GM1, f"{GM1}_{n}_LOD0")
def g2(n): return (GM2, f"{GM2}_{n}")
def node(model, n): return (model, f"{model}_{n}_LOD0")

# In the order of `Tile` in terrain/grass.rs. The last tile stays plain white.
# Each is about as wide as tall, so that its own ragged outline is the card's.
TILES = [
    ("tuft", scatter(1, [g1("mid_a"), g1("mid_b")], 2, 0.08)),
    ("bunch", scatter(2, [g2("d"), g2("c"), g1("mid_c")], 3, 0.2)),
    ("short", scatter(3, [g1("mid_c"), g1("large_a"), g1("mid_b")], 3, 0.1)),
    ("sward", scatter(4, [g1("large_a"), g1("tall_c"), g1("mid_a")], 3, 0.16)),
    ("tall", scatter(5, [g1("tall_a"), g1("tall_c"), g1("tall_b"), g1("mid_a")], 6, 0.42)),
    ("reedy", scatter(6, [g2("e"), g1("tall_a"), g2("d")], 3, 0.4)),
    ("clumps", scatter(7, [g2("c"), g1("large_b"), g1("tall_b"), g1("mid_a")], 5, 0.24, (0.7, 1.3))),
    ("dandelion", scatter(8, [node("dandelion_01", "a"), node("dandelion_01", "b"), g1("mid_c")], 4, 0.55)),
    ("nettle", scatter(9, [node("nettle_plant", "tall_a"), node("nettle_plant", "tall_b"),
                           node("nettle_plant", "medium_a")], 7, 0.3, (0.8, 1.15))),
    ("weed", scatter(10, [node("weed_plant_02", "a"), node("weed_plant_02", "b"), g1("mid_b")], 3, 0.1)),
    ("celandine", scatter(11, [node("celandine_01", "c"), node("celandine_01", "d"), g1("mid_c")], 3, 0.45)),
    ("daisy", scatter(12, [node("celandine_01", "c"), g1("tall_c"), node("celandine_01", "d")], 4, 0.5)),
    ("periwinkle", scatter(13, [node("periwinkle_plant", "03"), node("periwinkle_plant", "05"),
                                g1("mid_a")], 4, 0.4)),
    ("fern", scatter(14, [("fern_02", "fern_02_b"), ("fern_02", "fern_02_a")], 2, 0.3)),
    ("thistle", scatter(15, [node("periwinkle_plant", "01"), node("periwinkle_plant", "02")], 3, 0.4)),
]
# Tiles whose yellow blossoms are turned white, and whose pink tropical ones the
# purple of an English meadow, with their yellow leaves green again.
WHITEN = {"daisy"}
PURPLE = {"periwinkle", "thistle"}
MODELS = sorted({plant[0][0] for _, plants in TILES for plant in plants})


def curl(url, to=None):
    done = subprocess.run(["curl", "-sfL", "--retry", "4", "-A", "asset-fetch/1.0", url]
                          + (["-o", str(to)] if to else []), check=True, capture_output=True)
    return done.stdout


def fetch(job):
    """One model: its glTF, buffers, leaf colour and leaf mask."""
    name, to = job
    files = json.loads(curl(f"https://api.polyhaven.com/files/{name}"))
    gltf = files["gltf"]["1k"]["gltf"]
    (to / "textures").mkdir(parents=True)
    curl(gltf["url"], to / "model.gltf")
    for path, part in gltf["include"].items():
        if path.endswith(".bin") or "_diff_" in path:
            target = (to / path).resolve()
            assert target.is_relative_to(to.resolve())
            curl(part["url"], target)
    mask = files.get("Alpha") or files["opacity"]
    curl(mask["1k"]["png"]["url"], to / "alpha.png")


class Model:
    def __init__(self, folder):
        gltf = json.loads((folder / "model.gltf").read_text())
        data = [(folder / b["uri"]).read_bytes() for b in gltf["buffers"]]

        def read(index):
            acc = gltf["accessors"][index]
            view = gltf["bufferViews"][acc["bufferView"]]
            kind = {5126: np.float32, 5123: np.uint16, 5125: np.uint32}[acc["componentType"]]
            wide = {"SCALAR": 1, "VEC2": 2, "VEC3": 3}[acc["type"]]
            start = view.get("byteOffset", 0) + acc.get("byteOffset", 0)
            stride = view.get("byteStride", 0) // np.dtype(kind).itemsize or wide
            flat = np.frombuffer(data[view["buffer"]], kind, stride * (acc["count"] - 1) + wide, start)
            return np.lib.stride_tricks.sliding_window_view(flat, wide)[::stride].copy()

        self.nodes = {}
        for n in gltf["nodes"]:
            tris, uvs = [], []
            for prim in gltf["meshes"][n["mesh"]]["primitives"]:
                at = read(prim["attributes"]["POSITION"])
                uv = read(prim["attributes"]["TEXCOORD_0"])
                index = read(prim["indices"]).reshape(-1, 3)
                tris.append(at[index])
                uvs.append(uv[index])
            tris = np.concatenate(tris)
            # Stand the plant on the origin.
            low, high = tris.min((0, 1)), tris.max((0, 1))
            tris -= [(low[0] + high[0]) / 2, low[1], (low[2] + high[2]) / 2]
            self.nodes[n["name"]] = (tris, np.concatenate(uvs))
        diffuse = next((folder / "textures").glob("*_diff_*"))
        self.colour = np.asarray(Image.open(diffuse).convert("RGB"), np.float32) / 255
        alpha = np.asarray(Image.open(folder / "alpha.png"))
        if alpha.ndim == 3:
            alpha = alpha[..., 0]
        self.alpha = alpha.astype(np.float32) / np.iinfo(alpha.dtype).max

    def sample(self, uv):
        h, w = self.alpha.shape
        x = (uv[:, 0] % 1 * w).astype(int).clip(0, w - 1)
        y = (uv[:, 1] % 1 * h).astype(int).clip(0, h - 1)
        ch, cw = self.colour.shape[:2]
        return self.colour[y * ch // h, x * cw // w], self.alpha[y, x]


def place(models, plants):
    """Triangles of a tile as seen: x right, y up, z towards the eye."""
    out = []
    for (model, name), x, z, yaw, size in plants:
        tris, uv = models[model].nodes[name]
        c, s = np.cos(yaw), np.sin(yaw)
        p = tris * size
        turned = np.stack([p[..., 0] * c + p[..., 2] * s, p[..., 1], -p[..., 0] * s + p[..., 2] * c], -1)
        out.append((model, turned + [x, 0.0, z], uv))
    return out


def seen(p):
    c, s = np.cos(TILT), np.sin(TILT)
    return np.stack([p[..., 0], p[..., 1] * c - p[..., 2] * s, p[..., 1] * s + p[..., 2] * c], -1)


def render(models, plants, rng):
    """RGBA of one tile and its width and height in metres."""
    parts = place(models, plants)
    every = np.concatenate([seen(t) for _, t, _ in parts]).reshape(-1, 3)
    left, right = np.quantile(every[:, 0], [0.002, 0.998])
    low, top = 0.0, np.quantile(every[:, 1], 0.999)
    size = TILE * SUPER
    wide, tall = (right - left) * 1.04, (top - low) * 1.02
    scale = np.array([size / wide, size / tall])
    xs, ys, zs, colours = [], [], [], []
    for model, tris, uv in parts:
        v = seen(tris)
        screen = np.stack([(v[..., 0] - (left + right) / 2) * scale[0] + size / 2,
                           size - (v[..., 1] - low) * scale[1]], -1)
        a, b = screen[:, 1] - screen[:, 0], screen[:, 2] - screen[:, 0]
        area = 0.5 * np.abs(a[:, 0] * b[:, 1] - a[:, 1] * b[:, 0])
        count = np.ceil(area * 3.0).astype(int) + 4
        which = np.repeat(np.arange(len(tris)), count)
        r1, r2 = np.sqrt(rng.random(len(which))), rng.random(len(which))
        bary = np.stack([1 - r1, r1 * (1 - r2), r1 * r2], -1)[..., None]
        point = (screen[which] * bary).sum(1)
        depth = (v[which, :, 2] * bary[..., 0]).sum(1)
        colour, alpha = models[model].sample((uv[which] * bary).sum(1))
        # A little light from above and the front, and shade down among the stems.
        normal = np.cross(tris[:, 1] - tris[:, 0], tris[:, 2] - tris[:, 0])
        normal /= np.linalg.norm(normal, axis=1, keepdims=True) + 1e-12
        lit = 0.82 + 0.28 * np.abs(normal @ np.array([0.3, 0.8, 0.5]))
        height = (tris[which, :, 1] * bary[..., 0]).sum(1) / max(top, 1e-6)
        shade = lit[which] * (0.55 + 0.6 * np.clip(height, 0, 1))
        keep = alpha > 0.5
        xs.append(point[keep, 0]), ys.append(point[keep, 1]), zs.append(depth[keep])
        colours.append(colour[keep] * shade[keep, None])
    x, y, z, colour = (np.concatenate(v) for v in (xs, ys, zs, colours))
    order = np.argsort(z, kind="stable")
    x, y = x[order].astype(int), y[order].astype(int)
    inside = (x >= 0) & (x < size) & (y >= 0) & (y < size)
    picture = np.zeros((size, size, 4), np.float32)
    picture[y[inside], x[inside], :3] = colour[order][inside].clip(0, 1)
    picture[y[inside], x[inside], 3] = 1.0
    small = picture.reshape(TILE, SUPER, TILE, SUPER, 4)
    alpha = small[..., 3].mean((1, 3))
    rgb = (small[..., :3] * small[..., 3:]).sum((1, 3)) / np.maximum(small[..., 3].sum((1, 3)), 1e-6)[..., None]
    return np.dstack([rgb, alpha]), wide, tall


def recolour(name, tile):
    r, g, b = tile[..., 0], tile[..., 1], tile[..., 2]
    if name in WHITEN:
        yellow = (r > g * 0.98) & (g > b * 1.8) & (r > 0.3)
        white = np.clip(r * 1.05, 0, 0.92)
        tile[yellow, 0], tile[yellow, 1], tile[yellow, 2] = white[yellow], white[yellow], white[yellow] * 0.9
    if name in PURPLE:
        yellowed = (r > g * 0.85) & (g > b * 1.5)
        tile[yellowed, 0] = g[yellowed] * 0.6
        tile[yellowed, 1] = g[yellowed] * 0.7
        pink = (r > g * 1.35) & (b > g * 1.02)
        red, sky = r[pink].copy(), b[pink].copy()
        tile[pink, 0], tile[pink, 2] = red * 0.6, sky * 1.05


def bleed(rgb, alpha):
    """Fill empty texels from their neighbours, so that mips keep the colour."""
    rgb, have = rgb.copy(), alpha > 0.02
    levels = []
    c, w = rgb * have[..., None], have.astype(np.float32)
    while c.shape[0] > 1:
        levels.append((c, w))
        n = c.shape[0] // 2
        c = c.reshape(n, 2, n, 2, 3).sum((1, 3))
        w = w.reshape(n, 2, n, 2).sum((1, 3))
    fill = c / np.maximum(w, 1e-6)[..., None]
    for c, w in reversed(levels):
        fill = np.repeat(np.repeat(fill, 2, 0), 2, 1)
        has = w > 0
        fill[has] = c[has] / w[has][:, None]
    return fill


def shrink(tile):
    n = tile.shape[0] // 2
    return tile.reshape(n, 2, n, 2, 4).mean((1, 3))


def covering(alpha, share):
    """`alpha` scaled so that `share` of its texels pass the cutoff."""
    if share <= 0:
        return alpha
    level = np.quantile(alpha, 1 - min(share, 1))
    return np.clip(alpha * (CUTOFF / max(level, 1e-3)), 0, 1)


def thicken(tile):
    """Leaves a texel or two wider, so that they outlast the first mips."""
    out = tile.copy()
    for axis, step in ((1, 1), (1, -1), (0, 1)):
        other = np.roll(out, step, axis)
        take = other[..., 3] > out[..., 3]
        out[take] = other[take]
    return out


def mips(tiles):
    """The atlas at every size, each tile shrunk on its own."""
    levels = []
    size = TILE
    current = [np.dstack([bleed(t[..., :3], t[..., 3]), t[..., 3]]) for t in tiles]
    # Kept band by band up the plant: over the whole tile the thick foot would
    # take all the coverage and the thin tips would vanish, leaving a flat bar.
    shares = [[(band[..., 3] > CUTOFF).mean() for band in np.split(t, BANDS)] for t in current]
    while size >= 1:
        atlas = np.zeros((size * ACROSS, size * ACROSS, 4), np.float32)
        for i, (tile, share) in enumerate(zip(current, shares)):
            out = tile.copy()
            if size < TILE:
                bands = BANDS if size % BANDS == 0 else 1
                wanted = share if bands > 1 else [np.mean(share)]
                for band, part in zip(np.split(out, bands), wanted):
                    band[..., 3] = covering(band[..., 3], part)
            y, x = divmod(i, ACROSS)
            atlas[y * size:(y + 1) * size, x * size:(x + 1) * size] = out
        levels.append(atlas)
        if size == 1:
            break
        current = [shrink(t) for t in current]
        size //= 2
    while levels[-1].shape[0] > 1:
        levels.append(shrink(levels[-1]))
    return levels


def main(ktx, preview=None):
    OUT.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        with ThreadPoolExecutor(6) as pool:
            list(pool.map(fetch, [(m, tmp / m) for m in MODELS]))
        models = {m: Model(tmp / m) for m in MODELS}
        rng = np.random.default_rng(0)
        tiles = []
        for name, plants in TILES:
            tile, wide, tall = render(models, plants, rng)
            recolour(name, tile)
            tile = thicken(tile)
            tiles.append(tile)
            leaf = tile[tile[..., 3] > 0.9][:, :3]
            linear = np.where(leaf <= 0.04045, leaf / 12.92, ((leaf + 0.055) / 1.055) ** 2.4)
            luma = (linear @ np.array([0.2126, 0.7152, 0.0722])).mean()
            print(f"{name}: {wide:.2f} m wide, {tall:.2f} m tall, mean light {luma:.3f}", flush=True)
        tiles.append(np.ones((TILE, TILE, 4), np.float32))
        paths = []
        for i, level in enumerate(mips(tiles)):
            path = tmp / f"level{i}.png"
            Image.fromarray((level * 255 + 0.5).astype(np.uint8), "RGBA").save(path)
            paths.append(str(path))
        if preview:
            top = Image.open(paths[0])
            back = Image.new("RGBA", top.size, (60, 40, 90, 255))
            Image.alpha_composite(back, top).convert("RGB").resize((1024, 1024)).save(preview)
        raw, out = tmp / "raw.ktx2", OUT / "tufts.ktx2"
        subprocess.run([ktx, "create", "--format", "R8G8B8A8_SRGB", "--assign-oetf", "srgb",
                        "--assign-primaries", "bt709", "--levels", str(len(paths)),
                        "--encode", "uastc", "--uastc-quality", "1", *paths, str(raw)], check=True)
        subprocess.run([ktx, "transcode", "--target", "bc7", "--zstd", "19", str(raw), str(out)], check=True)
        print(out.name, round(out.stat().st_size / 1e6, 1), "MB", flush=True)


if __name__ == "__main__":
    main(os.path.abspath(sys.argv[1]), *sys.argv[2:3])
