#!/usr/bin/env python3
"""Compose the foliage cards of the viewer from CC0 leaf scans and pack them.

    python3 scripts/foliage.py KTX_BINARY [LAND ...]

Needs curl, PIL, numpy and `ktx` 4.3 from Khronos. The game needs none of them:
crates/kepler-view/assets/foliage/leaves.ktx2 is committed. Leaves and bark are
scans (ambientCG LeafSets, Poly Haven bark); the twigs that hold them are drawn
here. One array for each homeland (valley: leaves.ktx2, else leaves_LAND.ktx2;
without LAND, all four), BC7 sRGB with alpha; the mipmaps keep the share of
covered pixels, so that crowns do not thin out with distance. The order of the
layers is the order of the constants in terrain/forest/tree.rs. Every array has
the same 14 slots: twigs, brown leaves, blossom and bark sit where the shader
looks for them; the others hold what that land grows.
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


# ---- the other homelands ----------------------------------------------------

def stretched(sprites, wide):
    """Scanned leaves made long and narrow: palm leaflets, willow leaves."""
    return [s.resize((max(2, round(s.height * wide)), s.height), Image.LANCZOS) for s in sprites]


def frond(seed, sprites, dead=False):
    """A date palm's leaf seen flat, foot at the bottom: a midrib with two rows of
    stiff narrow leaflets, ragged and with gaps; a dead one is torn and limp."""
    card = Card(seed)
    rng = card.rng
    rib = (150, 122, 80) if dead else (128, 132, 70)
    stem = card.twig((SIZE / 2, SIZE - 4), (SIZE / 2 + rng.uniform(-12, 12), 24), 15, 0.03, rib)
    leaflets = stretched(sprites, 0.14)
    spots = []
    for i in range(46):
        t = (i + rng.uniform(0, 0.8)) / 46
        at = stem[0][0] + (stem[-1][0] - stem[0][0]) * t
        for side in (-1, 1):
            if rng.random() < (0.28 if dead else 0.07):
                continue
            spread = rng.uniform(0.95, 1.25) - 0.6 * t
            if dead:
                spread = rng.uniform(0.15, 1.3)
            long = 270 * (1 - 0.55 * t * t) * min(1.0, 0.45 + 2.2 * t) * rng.uniform(0.75, 1.1)
            spots.append((at, -math.pi / 2 + side * spread, long))
    for at, heading, long in spots:
        tip = at + long * np.array([math.cos(heading), math.sin(heading)])
        over = max(1.0, abs(tip[0] - SIZE / 2) / (SIZE / 2 - 12), (14 - tip[1]) / long + 1)
        card.leaf(rng.choice(leaflets), at, heading, long / over, rng.uniform(0.7, 1.2))
    card.twig((SIZE / 2, SIZE - 4), tuple(stem[-4][0]), 9, 0.02, rib)
    return card.big


def feathers(seed, sprites):
    """Tamarisk: fine drooping plumes of tiny scale leaves."""
    card = Card(seed)
    rng = card.rng
    stem = card.twig((SIZE / 2, SIZE - 8), (SIZE / 2 + rng.uniform(-30, 30), SIZE * 0.34), 8)
    fine = stretched(sprites, 0.22)
    for k in range(26):
        a, head = stem[rng.randrange(1, 12)]
        angle = head + rng.choice((-1, 1)) * rng.uniform(0.3, 1.4)
        b = np.clip(a + rng.uniform(70, 200) * np.array([math.cos(angle), math.sin(angle)]), 45, SIZE - 45)
        points = card.twig(a, b, 3, 0.25, (112, 84, 66))
        for p, h in points:
            for side in (-1, 1):
                heading = h + side * rng.uniform(0.25, 0.8)
                long = rng.uniform(26, 46)
                if inside(p + long * np.array([math.cos(heading), math.sin(heading)]), 8):
                    card.leaf(rng.choice(fine), p, heading, long, rng.uniform(0.75, 1.25))
    return card.big


def sparse(seed, sprites, length, leaves, thorns=True):
    """A dry crooked twig fan with a few small leaves and thorns."""
    card = Card(seed)
    rng = card.rng
    card.big = twigs(seed)
    draw = ImageDraw.Draw(card.big)
    px = np.asarray(card.big.getchannel("A"))
    ys, xs = np.nonzero(px > 200)
    for _ in range(leaves):
        i = rng.randrange(len(xs))
        p = np.array([xs[i], ys[i]], float)
        heading = rng.uniform(0, math.tau)
        if inside(p, length + 4):
            card.leaf(rng.choice(sprites), p, heading, length * rng.uniform(0.7, 1.2), rng.uniform(0.7, 1.2))
    for _ in range(150 if thorns else 0):
        i = rng.randrange(len(xs))
        a = rng.uniform(0, math.tau)
        draw.line([(int(xs[i]), int(ys[i])), (int(xs[i] + 17 * math.cos(a)), int(ys[i] + 17 * math.sin(a)))],
                  fill=(150, 132, 104, 255), width=2)
    return card.big


def dates(seed):
    """Stalks hanging from the crown, heavy with small fruit."""
    card = Card(seed)
    rng = card.rng
    draw = ImageDraw.Draw(card.big)
    for _ in range(16):
        x = SIZE / 2 + rng.gauss(0, 55)
        end = np.array([x + rng.gauss(0, 50), rng.uniform(SIZE * 0.55, SIZE - 30)])
        card.twig((SIZE / 2, 12), tuple(end), 5, 0.1, (186, 142, 60))
        for _ in range(40):
            t = rng.uniform(0.45, 1.0)
            p = np.array([SIZE / 2, 12]) * (1 - t) + end * t + [rng.gauss(0, 14), rng.gauss(0, 14)]
            if inside(p, 14):
                k = rng.uniform(0.6, 1.15)
                draw.ellipse([*(p - (7, 11)), *(p + (7, 11))], fill=(int(160 * k), int(92 * k), int(30 * k), 255))
    return card.big


def diffuse(name):
    files = json.loads(curl(f"https://api.polyhaven.com/files/{name}"))
    im = Image.open(io.BytesIO(curl(files["Diffuse"]["1k"]["png"]["url"])))
    if im.mode.startswith("I"):
        im = Image.fromarray((np.asarray(im) >> 8).astype("uint8"))
    return im.convert("RGB").resize((SIZE, SIZE), Image.LANCZOS)


def grain(name):
    """The light and dark of a scan around 1."""
    g = np.asarray(diffuse(name).convert("L")).astype(np.float32)
    return g / g.mean()


def birch_bark():
    """White, with dark lenticels across and black patches."""
    rng = random.Random(31)
    base = np.array([196, 192, 182], np.float32) * (0.55 + 0.45 * grain("palm_tree_bark"))[..., None]
    im = Image.fromarray(np.clip(base, 0, 255).astype("uint8"))
    draw = ImageDraw.Draw(im)
    for _ in range(330):
        x, y = rng.uniform(0, SIZE), rng.uniform(0, SIZE)
        long, thick = rng.uniform(6, 46), rng.uniform(1, 4)
        v = rng.randint(34, 96)
        for dx in (-SIZE, 0, SIZE):
            draw.ellipse([x + dx - long / 2, y - thick / 2, x + dx + long / 2, y + thick / 2], fill=(v, v - 4, v - 10))
    for _ in range(16):
        x, y = rng.uniform(40, SIZE - 40), rng.uniform(40, SIZE - 40)
        for _ in range(14):
            u, v = x + rng.gauss(0, 14), y + rng.gauss(0, 6)
            draw.ellipse([u - rng.uniform(4, 16), v - 4, u + rng.uniform(4, 16), v + 4], fill=(44, 40, 36))
    return im.convert("RGBA")


def palm_bark():
    """The diamond stubs of cut leaves round a date palm's trunk."""
    rng = random.Random(33)
    im = Image.new("RGB", (SIZE, SIZE), (52, 40, 30))
    draw = ImageDraw.Draw(im)
    w, h = SIZE / 6, SIZE / 8
    for row in range(-1, 9):
        for col in range(-1, 7):
            x = (col + 0.5 * (row % 2)) * w + rng.uniform(-6, 6)
            y = row * h + rng.uniform(-4, 4)
            k = random.Random((row % 8) * 17 + col % 6).uniform(0.75, 1.2)
            shade = lambda c: tuple(int(v * k) for v in c)
            draw.polygon([(x - w * 0.56, y), (x, y - h * 0.75), (x + w * 0.56, y), (x, y + h * 0.75)],
                         fill=shade((126, 104, 78)))
            draw.polygon([(x - w * 0.56, y), (x, y + h * 0.15), (x + w * 0.56, y), (x, y + h * 0.75)],
                         fill=shade((82, 66, 50)))
    px = np.asarray(im.filter(ImageFilter.GaussianBlur(1.5))).astype(np.float32) * grain("bark_brown_02")[..., None]
    return Image.fromarray(np.clip(px, 0, 255).astype("uint8")).convert("RGBA")


def tinted(card, mean):
    """Recolour everything on a card to a mean colour, keeping its shades."""
    px = np.asarray(card).astype(np.float32)
    rgb, a = px[..., :3], px[..., 3]
    light = rgb @ np.array([0.21, 0.72, 0.07])
    px[..., :3] = light[..., None] * (np.array(mean) / max(light[a > 128].mean(), 1))
    return Image.fromarray(np.clip(px, 0, 255).astype("uint8"))


def land_cards(land):
    """The fourteen slots of a land's array, filled or empty."""
    sets = {n: leaves_of(n) for n in SETS}
    elm, brown, oak, spray, beech = (sets[n] for n in SETS)
    common = {8: twigs(9), 9: twigs(10, brown), 10: toned(blossom(11, beech), MEAN["beech"]), 13: bark()}
    if land == "desert":
        own = {
            0: toned(frond(21, beech), (96, 110, 62)),
            1: toned(frond(22, elm), (108, 118, 70)),
            2: tinted(frond(23, beech, True), (158, 128, 80)),
            3: toned(feathers(24, spray), (112, 126, 96)),
            4: toned(ash_small(25, elm), (104, 116, 62)),
            5: toned(sparse(26, beech, 22, 260), (118, 120, 82)),
            6: palm_bark(),
            7: dates(27),
        }
    elif land == "woods":
        own = {
            0: toned(broadleaf(41, beech, 40, 15, 11, 225), (106, 124, 46)),
            1: toned(broadleaf(42, oak, 42, 13, 10, 220), (112, 134, 62)),
            2: toned(broadleaf(43, elm, 46, 12, 9, 220), (116, 132, 80)),
            3: birch_bark(),
            4: toned(broadleaf(44, beech, 30, 18, 14, 225), (70, 96, 44)),
            5: toned(broadleaf(6, beech, 40, 15, 13, 225), MEAN["thorn"]),
            6: toned(bough(7, spray, False), MEAN["fir"]),
            7: toned(bough(8, spray, True), MEAN["pine"]),
            11: toned(clump(45, beech + elm, 26, 800, False), (110, 128, 56)),
            12: toned(clump(13, spray, 90, 240, True), MEAN["fir"]),
        }
    else:
        own = {
            0: toned(broadleaf(51, beech, 28, 18, 14, 225), (96, 106, 46)),
            1: toned(broadleaf(52, stretched(elm, 0.3), 58, 15, 11, 220), (118, 130, 100)),
            2: toned(clump(53, spray, 62, 430, True), (74, 94, 70)),
            3: birch_bark(),
            4: toned(sparse(54, beech, 24, 340, False), (92, 92, 52)),
            6: toned(broadleaf(55, beech, 38, 14, 10, 220), (102, 120, 48)),
            11: toned(clump(56, beech, 22, 900, False), (100, 114, 48)),
            12: toned(clump(57, spray, 58, 420, True), (74, 94, 70)),
        }
    own.update(common)
    empty = Image.new("RGBA", (SIZE, SIZE))
    return [own.get(n, empty) for n in range(len(LAYERS))]


def ash_small(seed, sprites):
    """Acacia: many tiny leaflets along fine stalks, airy."""
    card = Card(seed)
    rng = card.rng
    stem = card.twig((SIZE / 2, SIZE - 8), (SIZE / 2 + 10, SIZE * 0.3), 7)
    for k in range(34):
        a, head = stem[rng.randrange(1, 12)]
        angle = head + rng.choice((-1, 1)) * rng.uniform(0.3, 1.5)
        b = np.clip(a + rng.uniform(80, 200) * np.array([math.cos(angle), math.sin(angle)]), 40, SIZE - 40)
        rachis = card.twig(a, b, 3, 0.2, (108, 96, 64))
        light = rng.uniform(0.75, 1.2)
        for p, h in rachis[2::2]:
            for side in (-1, 1):
                heading = h + side * rng.uniform(1.0, 1.5)
                if inside(p + 26 * np.array([math.cos(heading), math.sin(heading)])):
                    card.leaf(rng.choice(sprites), p, heading, rng.uniform(18, 27), light)
    return card.big


def pack(ktx, pictures, name, tmp):
    chains = [mips(c) for c in pictures]
    files = []
    for level in range(len(chains[0])):
        for n, chain in enumerate(chains):
            p = f"{tmp}/{name}_{level:02}_{n:02}.png"
            chain[level].save(p)
            files.append(p)
    raw, out = f"{tmp}/{name}.raw.ktx2", OUT / f"{name}.ktx2"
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
        s.resize((SIZE * 5 // 2, SIZE * 3 // 2)).save(f"{sheet}.{name}.png")


def main(ktx, lands):
    OUT.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        for land in lands:
            if land == "valley":
                pack(ktx, cards(), "leaves", tmp)
            else:
                pack(ktx, land_cards(land), f"leaves_{land}", tmp)


if __name__ == "__main__":
    main(os.path.abspath(sys.argv[1]), sys.argv[2:] or ["valley", "desert", "woods", "snow"])
