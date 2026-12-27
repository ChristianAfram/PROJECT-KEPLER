#!/usr/bin/env python3
"""Compose the foliage cards of the viewer from CC0 leaf scans and pack them.

    python3 scripts/foliage.py KTX_BINARY [LAND ...]

Needs curl, PIL, numpy and `ktx` 4.3 from Khronos. The game needs none of them:
crates/kepler-view/assets/foliage/leaves.ktx2 is committed. Leaves, spruce and
pine shoots and bark are scans (ambientCG LeafSets, Poly Haven); the twigs that
hold them are drawn here. One array for each homeland (valley: leaves.ktx2, else
leaves_LAND.ktx2; without LAND, all four), BC7 sRGB with alpha.

A card is composed in metres, as large as it hangs in the crown (`CARDS`), with
leaves as long as they grow (`LEAF_M`); `foliage/sizes.txt` lists what was made,
and a test in terrain/forest/tree.rs holds the crowns to it. The mipmaps keep the
share of covered pixels, so that crowns do not thin out with distance; those of
bare twigs keep the true share, which the shader dithers. In the alpha of bark
is its height. The order of the layers is that of the constants in tree.rs;
every array has the same slots, so that the shader finds what all share.

FOLIAGE_CACHE names a directory to keep downloads in, FOLIAGE_SHEET a path for a
picture of the cards.
"""
import hashlib, io, json, math, os, random, subprocess, sys, tempfile, zipfile
from collections import deque
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

SIZE = 512
# Texels of the longer side while a card is composed.
FINE = 1100
CUTOFF = 0.5
OUT = Path(__file__).resolve().parent.parent / "crates/kepler-view/assets/foliage"
SETS = ["LeafSet001", "LeafSet012", "LeafSet016", "LeafSet024"]
LAYERS = ["oak_a", "oak_b", "beech", "poplar", "ash", "thorn", "fir", "pine",
          "twigs", "brown", "blossom", "clump_broad", "clump_conifer", "bark",
          "birch", "willow", "hazel", "bark_oak", "bark_birch", "bark_pine",
          "litter", "clump_fine", "twigs_hanging"]
# Bare wood: its mipmaps hold how much is covered, not a cut-out.
THIN = {"twigs", "twigs_hanging"}
# These keep their own colours; all others are brought to one mean lightness, and
# `leaves.wesl` gives each kind its own.
OWN_COLOURS = THIN | {"brown", "blossom"}
MEAN_LUMA = 0.12
# Levels in which cards are cut at half; smaller ones keep their true cover, which
# the shader dithers.
CUT_LEVELS = 3
# Width and length of each card where it hangs, metres; as `span` in tree.rs.
CARDS = {"oak_a": (0.95, 0.95), "oak_b": (0.95, 0.95), "beech": (0.9, 0.9), "poplar": (0.7, 0.9),
         "ash": (1.0, 1.0), "thorn": (0.6, 0.6), "hazel": (0.8, 0.8), "blossom": (0.7, 0.7),
         "birch": (0.6, 1.1), "willow": (0.6, 1.6), "twigs": (0.95, 0.95), "brown": (0.95, 0.95),
         "twigs_hanging": (0.6, 1.3), "litter": (1.1, 1.1), "clump_broad": (2.3, 2.3),
         "clump_fine": (1.8, 1.8), "fir": (1.3, 1.6), "pine": (1.0, 1.0), "clump_conifer": (2.2, 2.2),
         "frond": (1.6, 4.0), "dry_frond": (1.4, 4.0), "tamarisk": (0.8, 0.9), "acacia": (0.8, 0.8),
         "dry_thorn": (0.6, 0.6), "dates": (0.7, 1.2), "bilberry": (0.35, 0.35), "heath": (0.35, 0.35),
         "dwarf_birch": (0.45, 0.45), "scrub_willow": (0.6, 0.6), "juniper": (0.45, 0.45)}
# How long one leaf of each is, metres, without its stalk; of a conifer, one shoot.
LEAF_M = {"oak_a": 0.11, "oak_b": 0.10, "beech": 0.075, "poplar": 0.06, "ash": 0.075, "thorn": 0.04,
          "hazel": 0.085, "blossom": 0.05, "birch": 0.045, "willow": 0.10, "brown": 0.09,
          "litter": 0.085, "clump_broad": 0.10, "clump_fine": 0.055,
          "fir": 0.21, "pine": 0.17, "clump_conifer": 0.24, "frond": 0.42, "dry_frond": 0.4,
          "acacia": 0.075, "dry_thorn": 0.018, "bilberry": 0.024,
          "dwarf_birch": 0.016, "scrub_willow": 0.045}
# The mean colour (sRGB) of the leaves of a layer; the shader and the pictures of
# far trees rely on it (see tree.rs).
MEAN = {"oak": (82, 96, 44), "beech": (88, 108, 42), "ash": (98, 114, 54),
        "thorn": (72, 90, 40), "fir": (52, 70, 44), "pine": (72, 90, 68),
        "birch": (106, 124, 46), "poplar": (100, 118, 62), "willow": (114, 128, 84)}
TWIG = (78, 66, 52)
# Where the shoots are on the sheets of the conifers, texels.
SHOOTS = {"fir_tree_01": [(190, 0, 1010, 810)], "pine_tree_01": [(20, 30, 245, 465), (655, 335, 970, 540)]}


def curl(url):
    cache = os.environ.get("FOLIAGE_CACHE")
    kept = Path(cache) / hashlib.sha256(url.encode()).hexdigest()[:24] if cache else None
    if kept and kept.exists():
        return kept.read_bytes()
    data = subprocess.run(["curl", "-sfL", "--retry", "4", "-A", "asset-fetch/1.0", url],
                          check=True, capture_output=True).stdout
    if kept:
        kept.write_bytes(data)
    return data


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
    return cut_out(colour, opacity)


def cut_out(colour, opacity, least=0.25, small=4):
    """The separate things on a sheet, each upright with its foot down."""
    mask = np.asarray(opacity.resize((opacity.width // small, opacity.height // small))) > 100
    labels, found = pieces(mask)
    out = []
    for n, label, (x0, y0, x1, y1) in found:
        if n < found[0][0] * least:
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
    """A canvas of `wide` by `tall` metres, foot in the middle of the lower edge."""

    def __init__(self, seed, wide=1.0, tall=1.0):
        self.rng = random.Random(seed)
        self.wide, self.tall = wide, tall
        self.scale = FINE / max(wide, tall)
        self.big = Image.new("RGBA", (round(wide * self.scale), round(tall * self.scale)))
        self.leaves = 0

    def px(self, p):
        """Metres (right of the middle, up from the foot) to texels."""
        return np.array([(p[0] + self.wide / 2) * self.scale, (self.tall - p[1]) * self.scale])

    def holds(self, p, margin=0.012):
        return abs(p[0]) < self.wide / 2 - margin and margin < p[1] < self.tall - margin

    def twig(self, a, heading, long, thick, thin=0.3, bend=0.25, colour=TWIG, sag=0.0, steps=12):
        """A crooked, tapering shoot. Headings are radians from straight up, to the
        right; returns points along it with their headings."""
        draw = ImageDraw.Draw(self.big)
        p, points = np.array(a, float), []
        turn = self.rng.uniform(-bend, bend)
        for i in range(steps):
            heading += turn / steps + self.rng.uniform(-0.5, 0.5) * bend / math.sqrt(steps)
            # Heavy shoots turn towards the ground.
            heading += sag / steps * (1 if heading >= 0 else -1)
            q = p + long / steps * np.array([math.sin(heading), math.cos(heading)])
            if not self.holds(q):
                break
            w = max(1.0, thick * self.scale * (1 - (1 - thin) * i / steps))
            shade = self.rng.uniform(0.8, 1.15)
            c = tuple(min(255, int(v * shade)) for v in colour) + (255,)
            u, v = self.px(p), self.px(q)
            draw.line([tuple(u), tuple(v)], fill=c, width=max(1, round(w)))
            if w > 2.5:
                draw.ellipse([*(v - w / 2), *(v + w / 2)], fill=c)
            p = q
            points.append((p, heading))
        return points or [(p, heading)]

    def leaf(self, sprite, at, heading, long, light, flat=0.45):
        """Put a leaf with its stalk at `at`. It is turned out of the picture by
        chance: narrower and shorter, lighter or darker, now and then its pale side."""
        rng = self.rng
        roll, pitch = rng.uniform(flat, 1.0), rng.uniform(0.65, 1.0)
        tall = max(2, round(long * pitch * self.scale))
        broad = max(2, round(sprite.width / sprite.height * long * roll * self.scale))
        px = np.asarray(sprite.resize((broad, tall), Image.LANCZOS)).astype(np.float32)
        # One half of a leaf catches more light than the other: a fold at the midrib.
        fold = rng.uniform(-0.2, 0.2)
        u = np.linspace(-1, 1, broad)[None, :]
        v = np.linspace(1, -1, tall)[:, None]
        px[..., :3] *= (light * (1 + fold * np.sign(u) + 0.12 * v))[..., None]
        px[..., 0] *= rng.uniform(0.86, 1.16)
        if rng.random() < 0.14:
            grey = px[..., :3].mean(-1, keepdims=True)
            px[..., :3] = (px[..., :3] * 0.65 + grey * 0.35) * 1.12
        im = Image.fromarray(np.clip(px, 0, 255).astype("uint8"))
        turned = im.rotate(-math.degrees(heading), expand=True, resample=Image.BICUBIC)
        middle = np.array(at) + long * pitch / 2 * np.array([math.sin(heading), math.cos(heading)])
        corner = np.round(self.px(middle) - np.array(turned.size) / 2).astype(int)
        # A soft shadow of this leaf on whatever lies under it.
        soft = max(1.0, 0.003 * self.scale)
        off = corner + round(0.006 * self.scale)
        under = np.asarray(turned.getchannel("A").filter(ImageFilter.GaussianBlur(soft)))
        below = self.big.crop((*off, *(off + turned.size))).getchannel("A")
        shadow = Image.new("RGBA", turned.size, (10, 14, 6, 0))
        shadow.putalpha(Image.fromarray((under * 0.4 * (np.asarray(below) / 255)).astype("uint8")))
        self.paste(shadow, off)
        self.paste(turned, corner)
        self.leaves += 1

    def paste(self, im, corner):
        x, y = int(corner[0]), int(corner[1])
        box = (max(x, 0), max(y, 0), min(x + im.width, self.big.width), min(y + im.height, self.big.height))
        if box[0] < box[2] and box[1] < box[3]:
            own = im.crop((box[0] - x, box[1] - y, box[2] - x, box[3] - y))
            self.big.alpha_composite(own, box[:2])

    def dress(self, spots, sprites, long, flat=0.45):
        """Leaves at `spots`, the farther ones first and darker."""
        self.rng.shuffle(spots)
        for n, (p, heading) in enumerate(spots):
            size = long * self.rng.uniform(0.72, 1.18)
            if self.holds(p) and self.holds(p + size * np.array([math.sin(heading), math.cos(heading)])):
                light = 0.62 + 0.40 * n / len(spots) + self.rng.gauss(0, 0.10)
                self.leaf(self.rng.choice(sprites), p, heading, size, min(max(light, 0.5), 1.2), flat)
        return self


def of(name, seed):
    card = Card(seed, *CARDS[name])
    card.name = name
    return card


def side(k, rng, low, high):
    return (1 if k % 2 else -1) * rng.uniform(low, high)


def shoot(card, points, long, apart, tuft, spots):
    """Leaves along a shoot, one to each side in turn, and `tuft` round its end."""
    rng = card.rng
    done, last = 0.0, None
    for k, (p, h) in enumerate(points[2:]):
        done += 0 if last is None else float(np.linalg.norm(p - last))
        last = p
        if done >= apart or k == 0:
            done = 0.0
            for s in ((-1, 1) if rng.random() < 0.35 else (rng.choice((-1, 1)),)):
                spots.append((p, h + s * rng.uniform(0.5, 1.2)))
    tip, h = points[-1]
    for k in range(tuft):
        turn = (k - (tuft - 1) / 2) / max(tuft - 1, 1) * 2.7
        spots.append((tip + long * 0.12 * np.array([math.sin(h + turn), math.cos(h + turn)]),
                      h + turn + rng.uniform(-0.3, 0.3)))


def spray(name, seed, sprites, shoots, apart, tuft, wide=(0.45, 1.1), flat=0.45, sag=0.0, share=0.5):
    """One twig: a crooked stem with shoots to both sides, leaves along them and in
    a tuft at each end, and sky between one shoot and the next."""
    card, long = of(name, seed), LEAF_M[name]
    rng, spots = card.rng, []
    stem = card.twig((0, 0.01), rng.uniform(-0.12, 0.12), card.tall * 0.78, 0.01 * card.tall, bend=0.35)
    shoot(card, stem[len(stem) // 2:], long, apart, tuft, spots)
    for k in range(shoots):
        t = 0.04 + 0.84 * (k + rng.uniform(0, 0.6)) / shoots
        p, h = stem[int(t * (len(stem) - 1))]
        reach = card.tall * share * (1 - 0.45 * t) * min(1, 0.6 + 2 * t) * rng.uniform(0.7, 1.1)
        one = card.twig(p, h + side(k, rng, *wide), reach, 0.0055 * card.tall, bend=0.4, sag=sag)
        shoot(card, one, long, apart, tuft, spots)
        if rng.random() < 0.6 and len(one) > 6:
            q, g = one[len(one) // 2]
            two = card.twig(q, g + side(k // 2, rng, 0.5, 1.0), reach * 0.5, 0.004 * card.tall, bend=0.4)
            shoot(card, two, long, apart, tuft, spots)
    return card.dress(spots, sprites, long, flat)


def ash(name, seed, sprites, count=9, pairs=4, long=None, reach=0.3):
    """Feathered leaves: rows of leaflets along stalks."""
    card, long = of(name, seed), long or LEAF_M[name]
    rng, spots = card.rng, []
    stem = card.twig((0, 0.01), rng.uniform(-0.1, 0.1), card.tall * 0.68, 0.009)
    for k in range(count):
        t = 0.08 + 0.92 * k / (count - 1)
        p, h = stem[int(t * (len(stem) - 1))]
        turn = side(k, rng, 0.4, 1.4) if k < count - 1 else 0
        stalk = card.twig(p, h + turn, reach * rng.uniform(0.75, 1.1), 0.003, 0.6, 0.4, (96, 104, 56), 0.4)
        for i in range(pairs):
            q, g = stalk[min(len(stalk) - 1, 2 + round(i * 9 / pairs))]
            spots += [(q, g + s * rng.uniform(0.75, 1.15)) for s in (-1, 1)]
        spots.append(stalk[-1])
    return card.dress(spots, sprites, long)


def curtain(name, seed, sprites, strands, apart, width=0.0035, flat=0.45):
    """Thin twigs that hang: the foot of the card is where they start."""
    card, long = of(name, seed), LEAF_M.get(name, 0.0)
    rng, spots = card.rng, []

    def leafed(run):
        done, s = rng.uniform(0, apart), rng.choice((-1, 1))
        for (a, h), (b, _) in zip(run, run[1:]):
            done += float(np.linalg.norm(b - a))
            if done >= apart:
                done = rng.uniform(-0.5, 0.4) * apart
                s = -s if rng.random() < 0.85 else s
                # Each on a stalk of its own, a little off the twig.
                turn = h + s * rng.uniform(0.15, 1.5)
                off = a + 0.22 * long * np.array([math.sin(turn), math.cos(turn)])
                spots.append((off, h + s * rng.uniform(-0.1, 1.1)))
        spots.append(run[-1])

    for k in range(strands):
        fan = (k + rng.uniform(0.1, 0.9)) / strands * 2 - 1
        # They part, and then lean over until they hang side by side.
        p, h, run = np.array([0.0, 0.01]), fan * 1.15, []
        steps, reach = 34, card.tall * rng.uniform(0.6, 0.97)
        draw = ImageDraw.Draw(card.big)
        for i in range(steps):
            h = h * 0.88 + rng.gauss(0, 0.045)
            q = p + reach / steps * np.array([math.sin(h), math.cos(h)])
            if not card.holds(q):
                break
            thick = max(1, round((width * (1.5 - i / steps)) * card.scale))
            tone = rng.uniform(0.8, 1.15)
            draw.line([tuple(card.px(p)), tuple(card.px(q))], fill=tuple(int(v * tone) for v in TWIG) + (255,), width=thick)
            p = q
            run.append((p, h))
        for a, h in run[5::4]:
            if rng.random() < (0.5 if sprites else 0.85):
                one = card.twig(a, h + rng.choice((-1, 1)) * rng.uniform(0.3, 0.8), rng.uniform(0.08, 0.24),
                                0.0024, 0.8, 0.3, sag=-0.5, steps=7)
                if sprites:
                    leafed(one)
        if sprites:
            leafed(run[4:])
    return card.dress(spots, sprites, long, flat) if sprites else card


def bare(name, seed, brown=()):
    """A bare twig down to its last fine ends; with `brown`, a few dead leaves on it."""
    card = of(name, seed)
    rng, tips = card.rng, []
    stem = card.twig((0, 0.01), rng.uniform(-0.1, 0.1), card.tall * 0.95, 0.010, 0.25, 0.4, steps=16)
    for k in range(13):
        t = 0.1 + 0.85 * (k + rng.uniform(0, 0.5)) / 13
        p, h = stem[int(t * (len(stem) - 1))]
        reach = card.tall * 0.52 * (1 - 0.55 * t) * rng.uniform(0.7, 1.15)
        one = card.twig(p, h + side(k, rng, 0.4, 1.0), reach, 0.0055, 0.4, 0.45)
        for i, (q, g) in enumerate(one[2:]):
            if rng.random() < 0.62:
                two = card.twig(q, g + side(i, rng, 0.4, 0.95), reach * rng.uniform(0.2, 0.42), 0.0032, 0.7, 0.4, steps=6)
                tips.append(two[-1])
                if rng.random() < 0.5 and len(two) > 3:
                    card.twig(two[3][0], two[3][1] + side(i, rng, 0.4, 0.9), reach * 0.16, 0.0024, 0.9, 0.3, steps=4)
        tips.append(one[-1])
    for p, h in rng.sample(tips, min(11, len(tips))) if brown else []:
        card.leaf(rng.choice(brown), p, h + rng.uniform(-1.2, 1.2) + math.pi * rng.randint(0, 1),
                  LEAF_M["brown"] * rng.uniform(0.7, 1.0), rng.uniform(0.6, 0.95))
    return card


def blossom(seed, sprites):
    """Young leaves and clusters of white flowers along a twig."""
    card = spray("blossom", seed, sprites, 8, 0.09, 3)
    rng = card.rng
    draw = ImageDraw.Draw(card.big)
    solid = np.argwhere(np.asarray(card.big.getchannel("A")) > 200)
    for _ in range(44):
        c = solid[rng.randrange(len(solid))][::-1].astype(float)
        for _ in range(rng.randint(3, 7)):
            r = 0.012 * card.scale
            p = c + [rng.gauss(0, 2.2 * r), rng.gauss(0, 2.2 * r)]
            white = rng.randint(200, 245)
            for a in range(5):
                q = p + r * np.array([math.cos(a * 1.257), math.sin(a * 1.257)])
                draw.ellipse([*(q - 0.8 * r), *(q + 0.8 * r)], fill=(white, white - rng.randint(4, 22), white - 8, 255))
            draw.ellipse([*(p - 0.4 * r), *(p + 0.4 * r)], fill=(190, 160, 70, 255))
    return card


def clump(name, seed, sprites, boughs, twigs, apart, tuft):
    """The end of a bough with all its twigs, for trees seen from further away:
    ragged, with sky in it, and the leaves no bigger than near by."""
    card, long = of(name, seed), LEAF_M[name]
    rng, spots = card.rng, []
    for b in range(boughs):
        fan = (b + 0.5) / boughs * 2 - 1
        limb = card.twig((0, 0.02), fan * 1.15 + rng.uniform(-0.1, 0.1),
                         card.tall * rng.uniform(0.6, 0.98) * (1 - 0.3 * abs(fan)), 0.014, 0.3, 0.5, steps=20)
        for k in range(twigs):
            t = 0.22 + 0.78 * (k + rng.uniform(0, 0.9)) / twigs
            p, h = limb[min(len(limb) - 1, int(t * len(limb)))]
            one = card.twig(p, h + side(k, rng, 0.3, 1.25), card.tall * 0.24 * rng.uniform(0.5, 1.1), 0.005, bend=0.5, steps=8)
            shoot(card, one, long, apart, tuft, spots)
        shoot(card, limb[len(limb) // 2:], long, apart, tuft, spots)
    return card.dress(spots, sprites, long)


def litter(seed, sprites):
    """Single leaves on the ground, more in the middle, none touching a border."""
    card = of("litter", seed)
    for _ in range(170):
        r, a = 0.5 * card.rng.random() ** 0.55, card.rng.uniform(0, math.tau)
        p = np.array([r * math.cos(a), card.tall / 2 + r * math.sin(a)])
        if card.holds(p, 0.09):
            card.leaf(card.rng.choice(sprites), p, card.rng.uniform(0, math.tau), LEAF_M["litter"] * card.rng.uniform(0.6, 1.1),
                      card.rng.uniform(0.65, 1.2), 0.6)
    return card


def bough(name, seed, sprites, gap=0.06):
    """A flat bough of a spruce: side twigs that sweep forward, shorter to the tip,
    each set with short shoots."""
    card, long = of(name, seed), LEAF_M[name]
    rng, spots = card.rng, []
    stem = card.twig((0, 0.01), rng.uniform(-0.06, 0.06), card.tall * 0.86, 0.014, 0.25, 0.15, steps=24)
    for i in range(round(card.tall * 0.86 / gap)):
        t = i * gap / (card.tall * 0.86)
        p, h = stem[min(len(stem) - 1, int(t * len(stem)))]
        for s in (-1, 1):
            if rng.random() < 0.12:
                continue
            reach = card.wide * 0.52 * (1 - 0.72 * t) * min(1, 0.45 + 2.5 * t) * rng.uniform(0.6, 1.1)
            one = card.twig(p, h + s * rng.uniform(0.7, 1.05), reach, 0.005, 0.5, 0.25, steps=8)
            shoot(card, one, long, 0.10, 1, spots)
    spots.append(stem[-1])
    return card.dress(spots, sprites, long, 0.7)


def tufted(name, seed, sprites, shoots=17):
    """A pine's twig: brushes of long needles at the ends, bare wood behind them."""
    card, long = of(name, seed), LEAF_M[name]
    rng, spots = card.rng, []
    stem = card.twig((0, 0.01), rng.uniform(-0.1, 0.1), card.tall * 0.72, 0.013, 0.4, 0.4)
    ends = [stem[-1]]
    for k in range(shoots):
        p, h = stem[2 + (k * 9) // shoots]
        ends.append(card.twig(p, h + side(k, rng, 0.45, 1.15), card.tall * rng.uniform(0.15, 0.42), 0.007, 0.6, 0.6)[-1])
    for p, h in ends:
        for k in range(6):
            turn = (k - 2.5) * 0.55 + rng.uniform(-0.2, 0.2)
            back = p - 0.05 * np.array([math.sin(h), math.cos(h)])
            spots.append((back, h + turn))
    return card.dress(spots, sprites, long, 0.7)


def toned(card, mean, strength=1.0):
    """Shift the leaves (not the wood) of a card to a mean colour."""
    px = np.asarray(card.big).astype(np.float32)
    rgb, a = px[..., :3], px[..., 3]
    leafy = (a > 128) & (rgb[..., 1] > rgb[..., 0] * 1.03)
    if leafy.sum() > 100:
        gain = np.array(mean) / rgb[leafy].mean(axis=0)
        px[..., :3] = np.where(leafy[..., None], rgb * (1 + (gain - 1) * strength), rgb)
    card.big = Image.fromarray(np.clip(px, 0, 255).astype("uint8"))
    return card


def linear(c):
    return np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)


def srgb(c):
    return np.where(c <= 0.0031308, c * 12.92, 1.055 * np.maximum(c, 0) ** (1 / 2.4) - 0.055)


def shrunk(im):
    """To the size of a layer, colours weighted by what is covered."""
    px = np.asarray(im).astype(np.float32) / 255
    a = px[..., 3:]
    both = np.dstack([linear(px[..., :3]) * a, a])
    small = np.dstack([np.asarray(Image.fromarray(both[..., n]).resize((SIZE, SIZE), Image.BOX)) for n in range(4)])
    small[..., :3] /= np.maximum(small[..., 3:], 1e-4)
    return small


def mips(name, im):
    """All levels; alpha is scaled in the first few so that as much stays covered as
    at the top. The rest, and all of bare twigs, hold the true share."""
    if name.startswith("bark") or name == "palm_bark":
        px = np.asarray(im).astype(np.float32) / 255
        px = np.dstack([linear(px[..., :3]), px[..., 3]])
        levels = []
        while True:
            level = np.dstack([srgb(px[..., :3]), px[..., 3]])
            levels.append(Image.fromarray((np.clip(level, 0, 1) * 255 + 0.5).astype("uint8"), "RGBA"))
            if px.shape[0] == 1:
                return levels
            half = px.shape[0] // 2
            px = px.reshape(half, 2, half, 2, 4).mean((1, 3))
    px = shrunk(im)
    rgb, a = px[..., :3], px[..., 3]
    cover = (a >= CUTOFF).mean()
    inside_mean = (rgb * a[..., None]).sum((0, 1)) / max(a.sum(), 1)
    if name not in OWN_COLOURS:
        to = MEAN_LUMA / (inside_mean @ np.array([0.2126, 0.7152, 0.0722]))
        rgb, inside_mean = rgb * to, inside_mean * to
    weight, colour = a.copy(), rgb * a[..., None]
    levels = []
    while True:
        size = colour.shape[0]
        out_rgb = np.where(weight[..., None] > 1e-4, colour / np.maximum(weight[..., None], 1e-4), inside_mean)
        out_a = weight
        if 0 < len(levels) < CUT_LEVELS and name not in THIN:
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


# ---- bark ---------------------------------------------------------------------

def asset(name, kind):
    files = json.loads(curl(f"https://api.polyhaven.com/files/{name}"))
    im = Image.open(io.BytesIO(curl(files[kind]["1k"]["png"]["url"])))
    if im.mode.startswith("I"):
        im = Image.fromarray((np.asarray(im) >> 8).astype("uint8"))
    return im


def levelled(g, wide):
    """A scan without its broad lights and shades; it still repeats."""
    im = Image.fromarray(np.tile(g, (3, 3)).astype(np.float32))
    soft = np.asarray(im.resize((SIZE * 3 // wide,) * 2, Image.BOX).resize((SIZE * 3,) * 2, Image.BICUBIC))
    return g / np.maximum(soft[SIZE:2 * SIZE, SIZE:2 * SIZE], 1e-3)


def bark(name, mean, own=0.5, deep=1.0):
    """A scan of bark brought to a mean colour, keeping `own` of its colours, its
    furrows darkened by `deep`; its height in alpha."""
    px = np.asarray(asset(name, "Diffuse").convert("RGB").resize((SIZE, SIZE), Image.LANCZOS)).astype(np.float32) + 1
    high = np.asarray(asset(name, "Displacement").convert("L").resize((SIZE, SIZE), Image.LANCZOS)).astype(np.float32) + 1
    high = levelled(high, 60)
    high = np.clip(0.5 + (high - high.mean()) / (4 * high.std()), 0, 1)
    light = px @ np.array([0.21, 0.72, 0.07], np.float32)
    hue = px / light[..., None]
    hue = hue / hue.mean((0, 1)) * own + (1 - own)
    shade = levelled(light, 90) * (1 - deep * 0.6 * np.clip(0.55 - high, 0, 1) / 0.55)
    out = np.array(mean, np.float32) * hue * (shade / shade.mean())[..., None]
    return Image.fromarray(np.dstack([np.clip(out, 0, 255), high * 255]).astype("uint8"), "RGBA")


def birch_bark():
    """White paper with dark lenticels across, black scars like brows where boughs
    were, and rough black plates here and there."""
    rng, dice = random.Random(31), np.random.default_rng(31)
    def bands(across, down, seed):
        n = np.random.default_rng(seed).normal(size=(down, across)).astype(np.float32)
        n = np.tile(n, (3, 3))
        im = Image.fromarray(n).resize((SIZE * 3, SIZE * 3), Image.BICUBIC)
        n = np.asarray(im)[SIZE:2 * SIZE, SIZE:2 * SIZE]
        return n / n.std()
    paper = 1 + 0.035 * bands(4, 90, 1) + 0.03 * bands(5, 11, 2) + 0.02 * bands(200, 200, 3)
    rosy = 0.012 * bands(3, 14, 4)[..., None] * np.array([1.0, 0.1, -0.8], np.float32)
    base = np.array([203, 199, 189], np.float32) * (paper[..., None] + rosy)
    dark = Image.new("L", (SIZE * 2, SIZE * 2))
    draw = ImageDraw.Draw(dark)
    def line(x, y, long, thick, v):
        for dx in (-2 * SIZE, 0, 2 * SIZE):
            for dy in (-2 * SIZE, 0, 2 * SIZE):
                draw.ellipse([x + dx - long / 2, y + dy - thick / 2, x + dx + long / 2, y + dy + thick / 2], fill=v)
    for _ in range(420):
        long = min(150, 12 * math.exp(rng.gauss(0.5, 0.8)))
        line(rng.uniform(0, 2 * SIZE), rng.uniform(0, 2 * SIZE), long, rng.uniform(1.5, 5), rng.randint(110, 225))
    for _ in range(9):
        x, y = rng.uniform(0, 2 * SIZE), rng.uniform(0, 2 * SIZE)
        # The brow over a scar.
        for k in range(-16, 17):
            line(x + k * 4.5, y + abs(k) ** 1.25 * 1.5, 14, 15 - abs(k) * 0.55, 235)
        line(x, y + 14, 34, 22, 240)
    for _ in range(7):
        x, y = rng.uniform(0, 2 * SIZE), rng.uniform(0, 2 * SIZE)
        for _ in range(26):
            line(x + rng.gauss(0, 22), y + rng.gauss(0, 34), rng.uniform(8, 34), rng.uniform(5, 15), rng.randint(170, 240))
    mark = np.asarray(dark.resize((SIZE, SIZE), Image.LANCZOS)).astype(np.float32)[..., None] / 255
    out = base * (1 - mark) + np.array([46, 42, 38], np.float32) * mark
    high = 0.62 + 0.05 * bands(4, 90, 1) - 0.3 * mark[..., 0]
    return Image.fromarray(np.dstack([np.clip(out, 0, 255), np.clip(high, 0, 1) * 255]).astype("uint8"), "RGBA")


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
    grain = np.asarray(asset("bark_brown_02", "Diffuse").convert("L").resize((SIZE, SIZE))).astype(np.float32)
    px = np.asarray(im.filter(ImageFilter.GaussianBlur(1.5))).astype(np.float32) * (grain / grain.mean())[..., None]
    high = px.mean(-1) / px.mean() * 0.5
    return Image.fromarray(np.dstack([np.clip(px, 0, 255), np.clip(high, 0, 1) * 255]).astype("uint8"), "RGBA")


# ---- the other homelands ----------------------------------------------------

def stretched(sprites, wide):
    """Scanned leaves made long and narrow: palm leaflets, willow leaves."""
    return [s.resize((max(2, round(s.height * wide)), s.height), Image.LANCZOS) for s in sprites]


def frond(name, seed, sprites, dead=False):
    """A date palm's leaf seen flat: a midrib with two rows of stiff narrow
    leaflets, ragged and with gaps; a dead one is torn and limp."""
    card, long = of(name, seed), LEAF_M[name]
    rng, spots = card.rng, []
    rib = (150, 122, 80) if dead else (128, 132, 70)
    stem = card.twig((0, 0.01), 0.0, card.tall * 0.93, 0.05, 0.2, 0.05, rib, steps=70)
    count = 105
    for i in range(count):
        t = 0.12 + 0.88 * (i + rng.uniform(0, 0.8)) / count
        p, h = stem[min(len(stem) - 1, int(t * len(stem)))]
        for s in (-1, 1):
            if rng.random() < (0.3 if dead else 0.06):
                continue
            spread = rng.uniform(0.15, 1.5) if dead else rng.uniform(0.85, 1.15) - 0.55 * t
            size = long * 1.75 * (1 - 0.5 * t * t) * min(1, 0.3 + 2.4 * t) * rng.uniform(0.75, 1.1)
            tip = p + size * np.array([math.sin(h + s * spread), math.cos(h + s * spread)])
            over = max(1, abs(tip[0]) / (card.wide / 2 - 0.02), (tip[1] - p[1]) / max(card.tall - 0.02 - p[1], 0.01))
            spots.append((p, h + s * spread, size / over))
    rng.shuffle(spots)
    narrow = stretched(sprites, 0.075)
    for n, (p, h, size) in enumerate(spots):
        card.leaf(rng.choice(narrow), p, h, size, rng.uniform(0.7, 1.2), 0.8)
    return card


def plumes(name, seed, colour, shoots=17, sag=0.6, fork=(0.3, 1.2)):
    """Fine plumes of green twigs with leaves like scales: tamarisk, juniper, heath."""
    card = of(name, seed)
    rng, tall = card.rng, card.tall
    stem = card.twig((0, 0.01), 0.0, tall * 0.75, 0.008 * tall)
    for k in range(shoots):
        p, h = stem[(k * 11) // shoots]
        one = card.twig(p, h + side(k, rng, *fork), tall * rng.uniform(0.25, 0.55), 0.0045 * tall, 0.6, 0.4, (112, 84, 66), sag)
        for q, g in one[1:]:
            for s in (-1, 1):
                tone = rng.uniform(0.7, 1.3)
                green = tuple(int(v * tone) for v in colour)
                two = card.twig(q, g + s * rng.uniform(0.25, 0.8), tall * rng.uniform(0.07, 0.17), 0.005 * tall, 0.6, 0.4, green, sag / 2, 6)
                for a, b in two[1:4:2]:
                    card.twig(a, b + rng.choice((-1, 1)) * 0.5, 0.05 * tall, 0.0045 * tall, 0.6, 0.2, green, steps=3)
    return card


def sparse(name, seed, sprites, leaves, thorns=0):
    """A dry crooked twig fan with a few small leaves and thorns."""
    card = of(name, seed)
    card.big = bare("dry_thorn" if thorns else name, seed).big
    rng = card.rng
    draw = ImageDraw.Draw(card.big)
    solid = np.argwhere(np.asarray(card.big.getchannel("A")) > 200)
    spot = lambda: solid[rng.randrange(len(solid))][::-1].astype(float)
    for _ in range(thorns):
        a, u = rng.uniform(0, math.tau), spot()
        v = u + 0.03 * card.scale * np.array([math.cos(a), math.sin(a)])
        draw.line([tuple(u), tuple(v)], fill=(168, 150, 122, 255), width=2)
    where = []
    for _ in range(leaves):
        u = spot()
        where.append((np.array([u[0] / card.scale - card.wide / 2, card.tall - u[1] / card.scale]), rng.uniform(0, math.tau)))
    return card.dress(where, sprites, LEAF_M[name])


def dates(name, seed):
    """Stalks hanging from the crown, heavy with small fruit; the crown is at the top."""
    card = of(name, seed)
    rng = card.rng
    draw = ImageDraw.Draw(card.big)
    for _ in range(18):
        run = card.twig((0, card.tall - 0.03), math.pi + rng.gauss(0, 0.22), card.tall * rng.uniform(0.5, 0.9), 0.012,
                        0.6, 0.3, (186, 142, 60))
        for _ in range(170):
            p, _ = run[rng.randrange(len(run) // 3, len(run))]
            p = p + [rng.gauss(0, 0.03), rng.gauss(0, 0.03)]
            if card.holds(p, 0.03):
                k, r = rng.uniform(0.6, 1.15), card.scale * 0.012
                c = card.px(p)
                draw.ellipse([*(c - (r, 1.6 * r)), *(c + (r, 1.6 * r))], fill=(int(160 * k), int(92 * k), int(30 * k), 255))
    return card


def tinted(card, mean):
    """Recolour everything on a card to a mean colour, keeping its shades."""
    px = np.asarray(card.big).astype(np.float32)
    rgb, a = px[..., :3], px[..., 3]
    light = rgb @ np.array([0.21, 0.72, 0.07])
    px[..., :3] = light[..., None] * (np.array(mean) / max(light[a > 128].mean(), 1))
    card.big = Image.fromarray(np.clip(px, 0, 255).astype("uint8"))
    return card


def shoots_of(model):
    """The photographed shoots on the twig sheet of a Poly Haven tree."""
    alpha, colour = asset(model, "twig_alpha").convert("L"), asset(model, "twig_diff").convert("RGB")
    return [leaf for box in SHOOTS[model] for leaf in cut_out(colour.crop(box), alpha.crop(box), 0.3)[:4 if model.startswith("fir") else 1]]


def land_cards(land):
    """What is in the slots of a land's array: name and picture, or nothing."""
    elm, brown, oak, round_ = (leaves_of(n) for n in SETS)
    fir, pine = shoots_of("fir_tree_01"), shoots_of("pine_tree_01")
    made = {
        8: bare("twigs", 9), 9: bare("brown", 10, brown), 13: ("bark", bark("bark_brown_02", (92, 80, 68))),
        20: litter(20, brown), 22: curtain("twigs_hanging", 22, None, 11, 0),
    }
    if land in ("valley", "woods"):
        made |= {
            0: toned(spray("oak_a", 1, oak, 13, 0.09, 5), MEAN["oak"]),
            1: toned(spray("oak_b", 2, oak, 14, 0.09, 5, (0.6, 1.25)), MEAN["oak"]),
            2: toned(spray("beech", 3, round_, 16, 0.045, 4, (0.5, 1.0)), MEAN["beech"]),
            5: toned(spray("thorn", 6, oak, 16, 0.024, 5), MEAN["thorn"]),
            6: toned(bough("fir", 7, fir), MEAN["fir"]),
            7: toned(tufted("pine", 8, pine), MEAN["pine"]),
            11: toned(clump("clump_broad", 12, oak + round_, 7, 17, 0.075, 5), MEAN["oak"]),
            12: toned(bough("clump_conifer", 13, fir, 0.07), MEAN["fir"]),
            14: toned(curtain("birch", 14, stretched(round_, 0.72), 13, 0.024), MEAN["birch"]),
            16: toned(spray("hazel", 16, round_, 13, 0.055, 4), MEAN["thorn"]),
            17: ("bark_oak", bark("jolcham_oak_bark_01", (104, 94, 80), 0.35, 1.0)),
            18: ("bark_birch", birch_bark()),
            19: ("bark_pine", bark("pine_bark", (118, 88, 68), 0.7, 0.8)),
            21: toned(clump("clump_fine", 21, round_, 8, 20, 0.04, 6), MEAN["birch"]),
        }
    if land == "valley":
        made |= {
            3: toned(spray("poplar", 4, round_, 15, 0.036, 4, (0.25, 0.7), 0.3), MEAN["poplar"]),
            4: toned(ash("ash", 5, elm, 15, 5), MEAN["ash"]),
            10: toned(blossom(11, round_), MEAN["beech"]),
            15: toned(curtain("willow", 15, stretched(elm, 0.2), 12, 0.026), MEAN["willow"]),
        }
    elif land == "desert":
        made |= {
            0: toned(frond("frond", 21, round_), (96, 110, 62)),
            1: toned(frond("frond", 22, elm), (108, 118, 70)),
            2: tinted(frond("dry_frond", 23, round_, True), (158, 128, 80)),
            3: plumes("tamarisk", 24, (112, 128, 98)),
            4: toned(spray("acacia", 25, feathered(), 17, 0.03, 4), (104, 116, 62)),
            5: toned(sparse("dry_thorn", 26, round_, 260, 170), (118, 120, 82)),
            6: ("palm_bark", palm_bark()),
            7: dates("dates", 27),
        }
    elif land == "woods":
        made |= {4: toned(spray("bilberry", 44, round_, 16, 0.014, 4), (70, 96, 44))}
    else:
        made |= {
            0: toned(spray("dwarf_birch", 51, round_, 20, 0.008, 5), (96, 106, 46)),
            1: toned(spray("scrub_willow", 52, stretched(elm, 0.4), 17, 0.02, 5), (118, 130, 100)),
            2: plumes("juniper", 53, (78, 98, 72), 26, 0.0, (0.2, 0.9)),
            4: plumes("heath", 54, (92, 98, 58), 20, -0.4, (0.2, 0.9)),
            6: toned(bough("fir", 7, fir), MEAN["fir"]),
            12: toned(bough("clump_conifer", 13, fir, 0.07), MEAN["fir"]),
            14: toned(curtain("birch", 14, stretched(round_, 0.72), 13, 0.024), MEAN["birch"]),
            18: ("bark_birch", birch_bark()),
        }
    made[11] = made.get(11) or toned(clump("clump_broad", 12, round_, 7, 17, 0.075, 5), MEAN["oak"])
    return made


def feathered():
    """The twice feathered leaves of an acacia, from those of a jacaranda."""
    sheet = asset("jacaranda_tree", "leaves_diff")
    alpha = asset("jacaranda_tree", "leaves_alpha").convert("L")
    return cut_out(sheet.convert("RGB"), alpha, 0.3)


def pack(ktx, made, name, tmp):
    chains, lines = [], []
    empty = [Image.new("RGBA", (SIZE >> n, SIZE >> n)) for n in range(SIZE.bit_length())]
    for slot in range(len(LAYERS)):
        one = made.get(slot)
        if one is None:
            chains.append(empty)
        elif isinstance(one, tuple):
            chains.append(mips(*one))
        else:
            label = one.name
            chain = mips(label, one.big)
            cover = (np.asarray(chain[0])[..., 3] >= 128).mean()
            lines.append(f"{name} {slot} {label} {one.wide} {one.tall} {LEAF_M.get(label, 0)} {one.leaves} {cover:.2f}")
            chains.append(chain)
    files = []
    for level in range(len(chains[0])):
        for n, chain in enumerate(chains):
            p = f"{tmp}/{name}_{level:02}_{n:02}.png"
            chain[level].save(p)
            files.append(p)
    print("\n".join(lines))
    sheet = os.environ.get("FOLIAGE_SHEET")
    if sheet:
        s = Image.new("RGB", (SIZE * 6, SIZE * 4), (150, 170, 200))
        for n, chain in enumerate(chains):
            cut = chain[0].getchannel("A").point(lambda v: 255 if v > 127 else 0)
            s.paste(chain[0], ((n % 6) * SIZE, (n // 6) * SIZE), None if n in (6, 13, 17, 18, 19) and not cut.getextrema()[0] == 0 else cut)
        s.save(f"{sheet}.{name}.png")
    raw, out = f"{tmp}/{name}.raw.ktx2", OUT / f"{name}.ktx2"
    subprocess.run([ktx, "create", "--format", "R8G8B8A8_SRGB", "--assign-oetf", "srgb",
                    "--assign-primaries", "bt709", "--levels", str(len(chains[0])),
                    "--layers", str(len(chains)), "--encode", "uastc", "--uastc-quality", "1",
                    *files, raw], check=True)
    subprocess.run([ktx, "transcode", "--target", "bc7", "--zstd", "19", raw, str(out)], check=True)
    print(out.name, round(out.stat().st_size / 1e6, 2), "MB")
    return lines


def main(ktx, lands):
    OUT.mkdir(parents=True, exist_ok=True)
    listed = OUT / "sizes.txt"
    kept = [l for l in listed.read_text().splitlines() if not l.startswith("#")] if listed.exists() else []
    with tempfile.TemporaryDirectory() as tmp:
        for land in lands:
            name = "leaves" if land == "valley" else f"leaves_{land}"
            kept = [l for l in kept if l.split()[0] != name] + pack(ktx, land_cards(land), name, tmp)
    head = "# array slot card, its width and length in metres, length of a leaf, leaves on it, share covered"
    listed.write_text("\n".join([head, *sorted(kept)]) + "\n")


if __name__ == "__main__":
    main(os.path.abspath(sys.argv[1]), sys.argv[2:] or ["valley", "desert", "woods", "snow"])
