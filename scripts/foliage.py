#!/usr/bin/env python3
"""Compose the foliage cards of the viewer from CC0 leaf scans and pack them.

    python3 scripts/foliage.py KTX_BINARY

Needs curl, PIL, numpy and `ktx` 4.3 from Khronos. The game needs none of them:
crates/kepler-view/assets/foliage/leaves.ktx2 is committed. Leaves and bark are
scans (ambientCG LeafSets, Poly Haven bark); the twigs that hold them are drawn
here. One array, BC7 sRGB with alpha; the mipmaps keep the share of covered
pixels, so that crowns do not thin out with distance. The order of `LAYERS` is
the order of the constants in terrain/forest/tree.rs.
"""
import io, json, math, os, random, subprocess, sys, tempfile, zipfile
from collections import deque
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

SIZE = 512
CUTOFF = 0.5
OUT = Path(__file__).resolve().parent.parent / "crates/kepler-view/assets/foliage"
SETS = ["LeafSet001", "LeafSet012", "LeafSet016", "LeafSet019", "LeafSet024"]
LAYERS = ["oak_a", "oak_b", "beech_a", "beech_b", "ash", "thorn", "fir", "pine",
          "twigs", "brown", "blossom", "clump_broad", "clump_conifer", "bark"]
# The mean colour (sRGB) of the leaves of a layer; the shader and the pictures of
# far trees rely on it (see tree.rs).
MEAN = {"oak": (82, 96, 44), "beech": (88, 108, 42), "ash": (98, 114, 54),
        "thorn": (72, 90, 40), "fir": (52, 70, 44), "pine": (72, 90, 68)}
TWIG = (78, 66, 52)


def curl(url):
    return subprocess.run(["curl", "-sfL", "--retry", "4", "-A", "asset-fetch/1.0", url],
                          check=True, capture_output=True).stdout


def pieces(mask):
    """Boxes of the connected parts of a small mask, biggest first."""
    seen = np.zeros(mask.shape, int)
    found = []
    for y, x in zip(*np.nonzero(mask)):
        if seen[y, x]:
            continue
        label = len(found) + 1
        seen[y, x] = label
        queue, box, n = deque([(y, x)]), [x, y, x, y], 0
        while queue:
            j, i = queue.popleft()
            n += 1
            box = [min(box[0], i), min(box[1], j), max(box[2], i), max(box[3], j)]
            for v, u in ((j + 1, i), (j - 1, i), (j, i + 1), (j, i - 1)):
                if 0 <= v < mask.shape[0] and 0 <= u < mask.shape[1] and mask[v, u] and not seen[v, u]:
                    seen[v, u] = label
                    queue.append((v, u))
        found.append((n, label, box))
    return seen, sorted(found, reverse=True)


def leaves_of(name):
    """The single leaves of a scanned set, each upright with its stalk down."""
    data = zipfile.ZipFile(io.BytesIO(curl(f"https://ambientcg.com/get?file={name}_1K-PNG.zip")))
    colour = Image.open(data.open(f"{name}_1K-PNG_Color.png")).convert("RGB")
    opacity = Image.open(data.open(f"{name}_1K-PNG_Opacity.png")).convert("L")
    small = 4
    mask = np.asarray(opacity.resize((opacity.width // small, opacity.height // small))) > 100
    labels, found = pieces(mask)
    out = []
    for n, label, (x0, y0, x1, y1) in found:
        if n < found[0][0] * 0.25:
            continue
        box = (x0 * small, y0 * small, (x1 + 1) * small, (y1 + 1) * small)
        own = Image.fromarray(((labels[y0:y1 + 1, x0:x1 + 1] == label) * 255).astype("uint8"))
        own = own.resize((box[2] - box[0], box[3] - box[1])).filter(ImageFilter.MaxFilter(5))
        alpha = Image.fromarray(np.minimum(np.asarray(opacity.crop(box)), np.asarray(own)))
        leaf = colour.crop(box).convert("RGBA")
        leaf.putalpha(alpha)
        if leaf.width > leaf.height:
            leaf = leaf.rotate(90, expand=True)
        out.append(leaf)
    return out


class Card:
    def __init__(self, seed):
        self.rng = random.Random(seed)
        self.big = Image.new("RGBA", (SIZE, SIZE))
        self.wood = Image.new("RGBA", (SIZE, SIZE))

    def twig(self, a, b, width, bend=0.12, colour=TWIG):
        """A crooked, tapering line; returns points along it with their headings."""
        draw = ImageDraw.Draw(self.big)
        a, b = np.array(a, float), np.array(b, float)
        side = np.array([a[1] - b[1], b[0] - a[0]])
        mid = (a + b) / 2 + side * self.rng.uniform(-bend, bend) * 2
        points = []
        for i in range(13):
            t = i / 12
            p = (1 - t) ** 2 * a + 2 * (1 - t) * t * mid + t * t * b
            p = p + [self.rng.uniform(-2, 2), self.rng.uniform(-2, 2)]
            points.append(p)
        for i in range(12):
            w = max(1, round(width * (1 - 0.75 * i / 12)))
            shade = self.rng.uniform(0.8, 1.15)
            c = tuple(int(v * shade) for v in colour) + (255,)
            draw.line([tuple(points[i]), tuple(points[i + 1])], fill=c, width=w)
            draw.ellipse([*(points[i + 1] - w / 2), *(points[i + 1] + w / 2)], fill=c)
        return [(points[i], math.atan2(*(points[i] - points[i - 1])[::-1])) for i in range(1, 13)]

    def leaf(self, sprite, at, heading, length, light, stalk=True):
        """Put a leaf with its stalk at `at`, pointing along `heading`."""
        k = length / sprite.height
        im = sprite.resize((max(1, round(sprite.width * k * self.rng.uniform(0.75, 1.05))), max(1, round(length))),
                           Image.LANCZOS)
        px = np.asarray(im).astype(np.float32)
        # One half of a leaf catches more light than the other: a fold at the midrib.
        fold = self.rng.uniform(-0.16, 0.16)
        u = np.linspace(-1, 1, im.width)[None, :]
        v = np.linspace(1, -1, im.height)[:, None]
        shade = light * (1 + fold * np.sign(u) + 0.10 * v)
        px[..., :3] *= shade[..., None]
        px[..., 0] *= self.rng.uniform(0.9, 1.12)
        im = Image.fromarray(np.clip(px, 0, 255).astype("uint8"))
        offset = np.array([math.cos(heading), math.sin(heading)]) * (length / 2)
        turned = im.rotate(-math.degrees(heading) - 90, expand=True, resample=Image.BICUBIC)
        corner = np.array(at) + offset - np.array(turned.size) / 2
        # A soft shadow of this leaf on whatever lies under it.
        under = turned.getchannel("A").filter(ImageFilter.GaussianBlur(5))
        shadow = Image.new("RGBA", turned.size, (8, 14, 4, 0))
        base_alpha = self.big.crop((*corner.astype(int) + 6, *(corner.astype(int) + 6 + turned.size))).getchannel("A")
        shadow.putalpha(Image.fromarray((np.asarray(under) * 0.45 * (np.asarray(base_alpha) / 255)).astype("uint8")))
        self.paste(shadow, corner + 6)
        self.paste(turned, corner)

    def paste(self, im, corner):
        layer = Image.new("RGBA", self.big.size)
        layer.paste(im, (int(corner[0]), int(corner[1])))
        self.big = Image.alpha_composite(self.big, layer)


def inside(p, margin=14):
    return all(margin < v < SIZE - margin for v in p)


def broadleaf(seed, sprites, length, sprays, per_spray, reach=200):
    """A branching twig with leaves in sprays round its ends: ragged, with gaps."""
    card = Card(seed)
    rng = card.rng
    base = (SIZE / 2 + rng.uniform(-20, 20), SIZE - 8)
    stem = card.twig(base, (SIZE / 2 + rng.uniform(-40, 40), SIZE * 0.36), 11)
    ends = [stem[-1]]
    for k in range(sprays - 1):
        a, head = stem[1 + (k * 10) // sprays]
        side = 1 if k % 2 else -1
        angle = head + side * rng.uniform(0.5, 1.25)
        far = reach * rng.uniform(0.55, 1.0)
        b = np.clip(a + far * np.array([math.cos(angle), math.sin(angle)]), 60, SIZE - 60)
        points = card.twig(a, b, 6)
        ends.append(points[-1])
        ends.append(points[5])
    spots = []
    for tip, head in ends:
        for k in range(per_spray):
            p = tip + [rng.gauss(0, length * 0.42), rng.gauss(0, length * 0.42)]
            away = math.atan2(*(p - tip)[::-1]) if k else head
            spots.append((p, away + rng.uniform(-0.5, 0.5)))
    rng.shuffle(spots)
    for n, (p, heading) in enumerate(spots):
        size = length * rng.uniform(0.7, 1.15)
        tip = p + size * np.array([math.cos(heading), math.sin(heading)])
        if inside(p) and inside(tip):
            # Deeper leaves are darker.
            light = 0.62 + 0.5 * n / len(spots) + rng.uniform(-0.1, 0.14)
            card.leaf(rng.choice(sprites), p, heading, size, light)
    return card.big


def ash(seed, sprites):
    """Pinnate leaves: rows of leaflets along stalks."""
    card = Card(seed)
    rng = card.rng
    stem = card.twig((SIZE / 2, SIZE - 8), (SIZE / 2 + 10, SIZE * 0.3), 9)
    for k in range(10):
        a, head = stem[(k * 12) // 10]
        angle = head + (1 if k % 2 else -1) * rng.uniform(0.6, 1.3)
        if k == 9:
            angle = head
        b = np.clip(a + rng.uniform(130, 215) * np.array([math.cos(angle), math.sin(angle)]), 40, SIZE - 40)
        rachis = card.twig(a, b, 4, 0.16, (96, 104, 56))
        light = rng.uniform(0.75, 1.2)
        for i in (2, 4, 6, 8, 10):
            p, h = rachis[i]
            for side in (-1, 1):
                heading = h + side * rng.uniform(0.75, 1.15)
                if inside(p + 66 * np.array([math.cos(heading), math.sin(heading)])):
                    card.leaf(rng.choice(sprites), p, heading, rng.uniform(50, 68), light * rng.uniform(0.85, 1.15))
        card.leaf(rng.choice(sprites), rachis[-1][0], rachis[-1][1], 52, light)
    return card.big


def bough(seed, sprites, tufted):
    """A conifer bough seen from above, base at the bottom."""
    card = Card(seed)
    rng = card.rng
    stem = card.twig((SIZE / 2, SIZE - 6), (SIZE / 2 + rng.uniform(-25, 25), 60), 12, 0.06)
    spots = []
    if tufted:
        for p, head in stem[2:]:
            for side in (-1, 1):
                angle = head + side * rng.uniform(0.6, 1.2)
                b = np.clip(p + rng.uniform(60, 190) * np.array([math.cos(angle), math.sin(angle)]), 70, SIZE - 70)
                card.twig(p, b, 5, 0.2)
                spots += [(b, angle + rng.uniform(-1.7, 1.7), rng.uniform(55, 85)) for _ in range(7)]
    else:
        for i, (p, head) in enumerate(stem):
            span = 215 * (1 - 0.72 * i / 12)
            for side in (-1, 1):
                for extra in (0.0, 0.45):
                    angle = head + side * rng.uniform(0.75, 1.2)
                    q = p + extra * (p - stem[max(i - 1, 0)][0])
                    spots.append((q, angle, span * rng.uniform(0.75, 1.05)))
        spots.append((stem[-2][0], stem[-1][1], 90))
    rng.shuffle(spots)
    for n, (p, heading, size) in enumerate(spots):
        card.leaf(rng.choice(sprites), p, heading, size, 0.68 + 0.55 * n / len(spots) + rng.uniform(-0.08, 0.1))
    return card.big


def twigs(seed, brown=()):
    """A dense fan of bare twigs; with `brown`, a few dead leaves still on it."""
    card = Card(seed)
    rng = card.rng
    stem = card.twig((SIZE / 2, SIZE - 6), (SIZE / 2 + rng.uniform(-40, 40), 100), 17)
    tips = []
    for k in range(17):
        a, head = stem[min(11, 1 + (k * 2) // 3)]
        angle = head + (1 if k % 2 else -1) * rng.uniform(0.35, 1.25)
        b = np.clip(a + rng.uniform(110, 240) * np.array([math.cos(angle), math.sin(angle)]), 25, SIZE - 25)
        points = card.twig(a, b, 9, 0.18)
        for p, h in points[1::2]:
            turn = h + rng.choice((-1, 1)) * rng.uniform(0.4, 1.1)
            end = np.clip(p + rng.uniform(35, 100) * np.array([math.cos(turn), math.sin(turn)]), 15, SIZE - 15)
            tips += card.twig(p, end, 5, 0.22)[-1:]
    for p, h in rng.sample(tips, min(22, len(tips))) if brown else []:
        heading = h + rng.uniform(-1.2, 1.2)
        if inside(p + 62 * np.array([math.cos(heading), math.sin(heading)])):
            card.leaf(rng.choice(brown), p, heading, rng.uniform(44, 62), rng.uniform(0.7, 1.05))
    return card.big


def blossom(seed, sprites):
    """Young leaves and clusters of white flowers."""
    card = Card(seed)
    card.big = broadleaf(seed, sprites, 50, 9, 4)
    rng = card.rng
    draw = ImageDraw.Draw(card.big)
    for _ in range(70):
        c = np.array([rng.gauss(SIZE / 2, 110), rng.gauss(SIZE * 0.45, 110)])
        for _ in range(rng.randint(3, 8)):
            p = c + [rng.gauss(0, 14), rng.gauss(0, 14)]
            if not inside(p, 20):
                continue
            white = rng.randint(205, 245)
            for a in range(5):
                q = p + 7 * np.array([math.cos(a * 1.257), math.sin(a * 1.257)])
                draw.ellipse([*(q - 6), *(q + 6)], fill=(white, white - rng.randint(4, 22), white - 8, 255))
            draw.ellipse([*(p - 3), *(p + 3)], fill=(190, 160, 70, 255))
    return card.big


def clump(seed, sprites, length, count, conifer):
    """Many small leaves, for the trees seen from further away."""
    card = Card(seed)
    rng = card.rng
    if conifer:
        for n in range(count):
            y = rng.uniform(0.08, 0.95)
            x = 0.5 + rng.uniform(-0.48, 0.48) * min(1.0, y * 1.15)
            heading = math.atan2(0.45, (x - 0.5) * 2.6) + rng.uniform(-0.4, 0.4)
            card.leaf(rng.choice(sprites), (x * SIZE, y * SIZE - 30), heading, length * rng.uniform(0.7, 1.2),
                      0.65 + 0.55 * n / count)
        return card.big
    centres = [(SIZE / 2, SIZE / 2)]
    centres += [(SIZE / 2 + 150 * math.cos(a), SIZE / 2 + 150 * math.sin(a))
                for a in [i * 0.9 + rng.uniform(-0.2, 0.2) for i in range(7)]]
    for n in range(count):
        c = np.array(rng.choice(centres))
        p = c + [rng.gauss(0, 38), rng.gauss(0, 38)]
        heading = rng.uniform(0, math.tau)
        if inside(p, length + 4):
            card.leaf(rng.choice(sprites), p, heading, length * rng.uniform(0.75, 1.2),
                      0.6 + 0.6 * n / count + rng.uniform(-0.1, 0.1))
    return card.big


def toned(card, mean, strength=1.0):
    """Shift the leaves (not the wood) of a card to a mean colour."""
    px = np.asarray(card).astype(np.float32)
    rgb, a = px[..., :3], px[..., 3]
    leafy = (a > 128) & (rgb[..., 1] > rgb[..., 0] * 1.03)
    if leafy.sum() > 100:
        gain = np.array(mean) / rgb[leafy].mean(axis=0)
        px[..., :3] = np.where(leafy[..., None], rgb * (1 + (gain - 1) * strength), rgb)
    return Image.fromarray(np.clip(px, 0, 255).astype("uint8"))


def linear(c):
    return np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)


def srgb(c):
    return np.where(c <= 0.0031308, c * 12.92, 1.055 * np.maximum(c, 0) ** (1 / 2.4) - 0.055)


def mips(card):
    """All levels; alpha is scaled in each so that as much stays covered as at the top."""
    px = np.asarray(card).astype(np.float32) / 255
    rgb, a = linear(px[..., :3]), px[..., 3]
    opaque = a.min() > 0.99
    cover = (a >= CUTOFF).mean()
    inside_mean = (rgb * a[..., None]).sum((0, 1)) / max(a.sum(), 1)
    weight = a.copy()
    colour = rgb * weight[..., None]
    levels = []
    while True:
        size = colour.shape[0]
        out_rgb = np.where(weight[..., None] > 1e-4, colour / np.maximum(weight[..., None], 1e-4), inside_mean)
        out_a = weight
        if levels and not opaque:
            lo, hi = 0.2, 6.0
            for _ in range(20):
                mid = (lo + hi) / 2
                lo, hi = (lo, mid) if (weight * mid >= CUTOFF).mean() > cover else (mid, hi)
            out_a = np.clip(weight * lo, 0, 1)
        im = np.dstack([srgb(out_rgb), out_a])
        levels.append(Image.fromarray((np.clip(im, 0, 1) * 255 + 0.5).astype("uint8"), "RGBA"))
        if size == 1:
            return levels
        half = lambda m: m.reshape(size // 2, 2, size // 2, 2, *m.shape[2:]).mean((1, 3))
        colour, weight = half(colour), half(weight)


def bark():
    files = json.loads(curl("https://api.polyhaven.com/files/bark_brown_02"))
    im = Image.open(io.BytesIO(curl(files["Diffuse"]["1k"]["png"]["url"])))
    if im.mode.startswith("I"):
        im = Image.fromarray((np.asarray(im) >> 8).astype("uint8"))
    return im.convert("RGB").resize((SIZE, SIZE), Image.LANCZOS).convert("RGBA")


def cards():
    sets = {n: leaves_of(n) for n in SETS}
    elm, brown, oak, spray, beech = (sets[n] for n in SETS)
    made = {
        "oak_a": toned(broadleaf(1, oak, 74, 11, 9), MEAN["oak"]),
        "oak_b": toned(broadleaf(2, oak, 70, 12, 8), MEAN["oak"]),
        "beech_a": toned(broadleaf(3, beech, 68, 11, 10), MEAN["beech"]),
        "beech_b": toned(broadleaf(4, beech, 62, 13, 9), MEAN["beech"]),
        "ash": toned(ash(5, elm), MEAN["ash"]),
        "thorn": toned(broadleaf(6, beech, 40, 15, 13, 225), MEAN["thorn"]),
        "fir": toned(bough(7, spray, False), MEAN["fir"]),
        "pine": toned(bough(8, spray, True), MEAN["pine"]),
        "twigs": twigs(9),
        "brown": twigs(10, brown),
        "blossom": toned(blossom(11, beech), MEAN["beech"]),
        "clump_broad": toned(clump(12, beech + oak, 34, 620, False), MEAN["oak"]),
        "clump_conifer": toned(clump(13, spray, 90, 240, True), MEAN["fir"]),
        "bark": bark(),
    }
    return [made[n] for n in LAYERS]


def main(ktx):
    OUT.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        chains = [mips(c) for c in cards()]
        files = []
        for level in range(len(chains[0])):
            for n, chain in enumerate(chains):
                p = f"{tmp}/{level:02}_{n:02}.png"
                chain[level].save(p)
                files.append(p)
        raw, out = f"{tmp}/raw.ktx2", OUT / "leaves.ktx2"
        subprocess.run([ktx, "create", "--format", "R8G8B8A8_SRGB", "--assign-oetf", "srgb",
                        "--assign-primaries", "bt709", "--levels", str(len(chains[0])),
                        "--layers", str(len(chains)), "--encode", "uastc", "--uastc-quality", "1",
                        *files, raw], check=True)
        subprocess.run([ktx, "transcode", "--target", "bc7", "--zstd", "19", raw, str(out)], check=True)
        print(out.name, round(out.stat().st_size / 1e6, 2), "MB")
        sheet = os.environ.get("FOLIAGE_SHEET")
        if sheet:
            s = Image.new("RGB", (SIZE * 5, SIZE * 3), (150, 170, 200))
            for n, chain in enumerate(chains):
                s.paste(chain[0], ((n % 5) * SIZE, (n // 5) * SIZE), chain[0])
            s.resize((SIZE * 5 // 2, SIZE * 3 // 2)).save(sheet)


if __name__ == "__main__":
    main(os.path.abspath(sys.argv[1]))
