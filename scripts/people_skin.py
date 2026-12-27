"""Skin and eyes for `people.py`. Of the scans only head, neck and hands are kept, on one page whose
layout is the same for every figure, so that a face can wear any page and any mix of two.
"""
import json, math

import numpy as np

from people_body import *

PAGE = (1024, 2048)
SCANS = "makehuman_system_assets/skins/{0}/{0}.mhmat"


def scan_file(work, name):
    folder = (work / "packs" / SCANS.format(name)).parent
    for mat in folder.glob("*.mhmat"):
        for line in mat.read_text(errors="replace").splitlines():
            if line.startswith("diffuseTexture"):
                return folder / line.split(None, 1)[1].strip()
    raise SystemExit(f"no skin called {name}")


def bare(body, forearm):
    """What shows: the head, the neck down to the collar, the hands and `forearm` 0..1 of the lower arm."""
    j = {n: body.joint[i] for n, i in B.items()}
    z = body.at[:, 2]
    fore = np.full(len(body.at), -1.0)
    for s in "lr":
        a, b = j["lowerarm_" + s], j["hand_" + s]
        side = np.sign(a[0]) == np.sign(body.at[:, 0])
        fore = np.where(side, (body.at - a) @ (b - a) / ((b - a) @ (b - a)), fore)
    arms = body.is_in("hand") | (body.is_in("lowerarm") & (fore > forearm))
    head = (body.is_in("head", "neck_01", "spine_03", "clavicle")) & (z > j["neck_01"][2] - .045 * body.k)
    return body.groups["body"] & (arms | head)


def islands(part):
    """The number of the uv island of each vertex: its lowest body vertex."""
    root = list(range(len(part.at)))

    def find(v):
        while root[v] != v:
            root[v] = root[root[v]]
            v = root[v]
        return v
    for f in part.faces:
        for v in f[1:]:
            root[find(v)] = find(f[0])
    top = np.array([find(v) for v in range(len(part.at))])
    low = np.full(len(part.at), 10 ** 9)
    np.minimum.at(low, top, part.src)
    return low[top]


class Layout:
    """Where each island of the scan goes on the page. Made once, from a grown figure."""

    def __init__(self, body):
        whole = split(body.ob, body.groups["body"], at=body.at)
        ids = islands(whole)
        shows = bare(body, .45)[whole.src]
        rects = []
        for i in np.unique(ids[shows]):
            uv = whole.uv[shows & (ids == i)]
            lo, hi = uv.min(0) - .004, uv.max(0) + .004
            rects.append([int(i), *lo, *hi])
        size = 2048
        rects.sort(key=lambda r: -(r[3] - r[1]) * (r[4] - r[2]))
        self.boxes, x, y, tall = {}, 0, 0, 0
        # The head as it is; the others on shelves below and beside it.
        head = rects[0]
        hw, hh = [int(round((head[3 + a] - head[1 + a]) * size)) for a in (0, 1)]
        self.boxes[head[0]] = (head[1:], (0, 0, hw, hh))
        shelves = [(hw + 2, 0, PAGE[0] - hw - 2, hh), (0, hh + 2, PAGE[0], PAGE[1] - hh - 2)]
        rest = rects[1:]
        self.shrink = 1.0
        while True:
            free, done, ok = [list(s) for s in shelves], {}, True
            rows = [[s[0], s[1], 0] for s in shelves]
            for r in rest:
                w, h = [max(int((r[3 + a] - r[1 + a]) * size * self.shrink), 4) for a in (0, 1)]
                for s, row in zip(shelves, rows):
                    if row[0] + w > s[0] + s[2]:
                        if row[1] + row[2] + 2 + h > s[1] + s[3] or w > s[2]:
                            continue
                        row[0], row[1], row[2] = s[0], row[1] + row[2] + 2, 0
                    if row[1] + h > s[1] + s[3]:
                        continue
                    done[r[0]] = (r[1:], (row[0], row[1], w, h))
                    row[0] += w + 2
                    row[2] = max(row[2], h)
                    break
                else:
                    ok = False
                    break
            if ok:
                break
            self.shrink *= .94
        self.boxes.update(done)
        print("  skin islands", len(self.boxes), "at", round(self.shrink, 2))

    def uv(self, part, ids):
        out = np.zeros_like(part.uv)
        for i in np.unique(ids):
            if i not in self.boxes:
                raise SystemExit("skin outside of the page")
            (u0, v0, u1, v1), (x, y, w, h) = self.boxes[i]
            m = ids == i
            t = np.clip((part.uv[m] - [u0, v0]) / [u1 - u0, v1 - v0], 0, 1)
            out[m] = np.stack([(x + t[:, 0] * w) / PAGE[0], (y + (1 - t[:, 1]) * h) / PAGE[1]], 1)
        return out

    def page(self, image, tone):
        from PIL import Image
        size = image.size[0]
        page = Image.new(image.mode, PAGE, tone)
        for (u0, v0, u1, v1), (x, y, w, h) in self.boxes.values():
            crop = image.crop((int(u0 * size), int((1 - v1) * size), int(u1 * size), int((1 - v0) * size)))
            page.paste(crop.resize((w, h), Image.LANCZOS), (x, y))
        return page


def skin(body, layout, forearm):
    part = split(body.ob, bare(body, forearm), SKIN, AS_IS, at=body.at)
    whole = split(body.ob, body.groups["body"], at=body.at)
    ids = dict(zip(map(tuple, np.column_stack([whole.src, np.round(whole.uv * 1e5)]).astype(int)), islands(whole)))
    mine = np.array([ids[tuple(q)] for q in np.column_stack([part.src, np.round(part.uv * 1e5)]).astype(int)])
    part.uv = layout.uv(part, mine)
    part.wear = blush(body)[part.src]
    return part


def blush(body):
    """Where sun, wind and work redden the skin, 0..1 a body vertex: nose, cheeks, ears, chin, knuckles."""
    b, k, j = body.at, body.k, {n: body.joint[i] for n, i in B.items()}
    n = len(b)
    near = lambda p, r: np.exp(-((b - p) ** 2).sum(1) / (2 * (r * k) ** 2))
    head = body.is_in("head") & body.groups["body"]
    eye = (j["eye_l"] + j["eye_r"]) / 2
    face = b[head & (np.abs(b[:, 0]) < .012 * k) & (b[:, 2] < eye[2]) & (b[:, 2] > eye[2] - .07 * k)]
    nose = face[np.argmin(face[:, 1])]
    out = near(nose, .014) + .5 * near(nose + [0, .01 * k, .018 * k], .012)
    for x in (-1, 1):
        cheek = b[head & (np.abs(b[:, 2] - eye[2] + .040 * k) < .006 * k) & (np.abs(b[:, 0] - x * .036 * k) < .008 * k)]
        if len(cheek):
            out += .75 * near(cheek[np.argmin(cheek[:, 1])], .017)
    out[body.groups.get("ears", np.zeros(n, bool))] = .8
    mouth = b[body.lips].mean(0) if hasattr(body, "lips") else nose - [0, 0, .035 * k]
    out += .35 * near(mouth - [0, .004 * k, .030 * k], .012)
    for s in "lr":
        wrist, tip = j["hand_" + s], body.tip[s]
        t = (b - wrist) @ (tip - wrist) / ((tip - wrist) @ (tip - wrist))
        hand = body.is_in("hand") & (np.sign(b[:, 0]) == np.sign(wrist[0]))
        out = np.where(hand, .55 * np.exp(-((t - .52) / .07) ** 2) + .45 * np.exp(-((t - .74) / .05) ** 2) + .4 * np.clip((t - .88) / .1, 0, 1), out)
    return np.clip(out, 0, 1)


def masks(body, work):
    """Where hair and beards grow, 0..1 a body vertex, and which vertices are lips."""
    from PIL import Image
    folder = work / "user/extensions/user_default/mpfb/data/targets"
    n = len(body.at)
    lips = sum(np.abs(target(folder, f"mouth/mouth-{p}lip-volume-incr", n)).max(1) for p in ("upper", "lower"))
    body.lips = lips > .35 * lips.max()
    man = body.spec["sex"] == 1
    dark = Image.open(scan_file(work, "young_african_male" if man else "young_african_female")).convert("L")
    a = np.asarray(dark.resize((512, 512)), float)
    whole = split(body.ob, body.groups["body"], at=body.at)
    px = np.clip((whole.uv * [511, -511] + [0, 511]).round().astype(int), 0, 511)
    lum = a[px[:, 1], px[:, 0]]
    scalp = np.zeros(n)
    np.maximum.at(scalp, whole.src, np.clip((46 - lum) / 16, 0, 1))
    k, eye = body.k, body.joint[B["eye_l"]]
    x, y, z = body.at.T
    ear_y = body.at[body.groups["ears"], 1].min() if "ears" in body.groups else eye[1] + .08 * k
    face = (y < ear_y + .012 * k) & (z < eye[2] + .030 * k)
    ear = body.groups.get("ears", np.zeros(n, bool))
    scalp = np.where(face | ear | ~body.is_in("head", "neck_01"), 0, scalp)
    # The scan's hair is cut short; let it grow a finger's breadth further down the brow and temples.
    every = np.array(list(edges_of([f for f in body.faces if all(body.groups["body"][v] for v in f)])), int)
    front = (z > eye[2] + .040 * k) & (y < ear_y + .02 * k)
    for share in (.75, .45):
        grown = scalp.copy()
        np.maximum.at(grown, every[:, 0], scalp[every[:, 1]] * share)
        np.maximum.at(grown, every[:, 1], scalp[every[:, 0]] * share)
        scalp = np.where(front, grown, scalp)
    mouth = body.at[body.lips].mean(0)
    corner = np.abs(body.at[body.lips, 0]).max()
    nose = body.at[body.is_in("head") & (np.abs(x) < .012 * k) & (z > mouth[2] + .008 * k) & (z < eye[2])]
    under_nose = nose[np.argmin(nose[:, 1])][2] - .010 * k
    # From the ear down along the cheek to the corner of the mouth.
    side = np.clip((np.abs(x) - corner) / (.045 * k), 0, 1)
    top = under_nose + (eye[2] - .020 * k - under_nose) * side ** 1.8
    chin = mouth[2] - .058 * k
    beard = np.clip((top - z) / (.007 * k), 0, 1) * np.clip((z - chin + .020 * k + .4 * np.clip(ear_y - y - .05 * k, 0, 1) * 0) / (.010 * k), 0, 1)
    beard *= np.clip((ear_y + .004 * k - y) / (.010 * k), 0, 1) * (z < eye[2])
    cheek = (np.abs(x) < corner * 1.05) & (z < under_nose + .002) & (z > mouth[2] - .012 * k)
    beard = np.where(body.lips | ear | ~body.is_in("head", "neck_01"), 0, beard)
    beard = np.where(cheek & (np.abs(x) > corner * .85) & (z < mouth[2] + .004), beard * .3, beard)
    return scalp, beard


def on_page(part, values, blur=2):
    """Vertex values painted on the page."""
    from PIL import Image, ImageFilter
    from scipy.interpolate import LinearNDInterpolator
    w, h = PAGE[0] // 2, PAGE[1] // 2
    out = np.zeros((h, w))
    uv = part.uv * [w, h]
    t = part.triangles()
    a = values[part.src]
    for tri in t:
        p = uv[tri]
        lo, hi = np.floor(p.min(0)).astype(int), np.ceil(p.max(0)).astype(int) + 1
        xs, ys = np.meshgrid(np.arange(max(lo[0] - 1, 0), min(hi[0] + 1, w)), np.arange(max(lo[1] - 1, 0), min(hi[1] + 1, h)))
        d = (p[1] - p[0])[0] * (p[2] - p[0])[1] - (p[2] - p[0])[0] * (p[1] - p[0])[1]
        if abs(d) < 1e-9 or xs.size == 0:
            continue
        q = np.stack([xs + .5 - p[0][0], ys + .5 - p[0][1]])
        b = (q[0] * (p[2] - p[0])[1] - (p[2] - p[0])[0] * q[1]) / d
        c = ((p[1] - p[0])[0] * q[1] - q[0] * (p[1] - p[0])[1]) / d
        ok = (b > -.12) & (c > -.12) & (b + c < 1.12)
        value = a[tri[0]] * (1 - b - c) + a[tri[1]] * b + a[tri[2]] * c
        out[ys[ok], xs[ok]] = value[ok]
    im = Image.fromarray(np.clip(out * 255, 0, 255).astype("uint8")).filter(ImageFilter.GaussianBlur(blur))
    return np.asarray(im, float) / 255


def scan_page(work, layout, scan):
    """Colour of one page. `scan` is a scan's name, or two and the share of the second, then a tone."""
    from PIL import Image
    names, _, tone = scan.partition("*")
    first, _, rest = names.partition("+")
    a = np.asarray(Image.open(scan_file(work, first)).convert("RGB"), float)
    if rest:
        second, share = rest.split(":")
        b = np.asarray(Image.open(scan_file(work, second)).convert("RGB"), float)
        share = float(share)
        a = np.exp(np.log(a + 4) * (1 - share) + np.log(b + 4) * share) - 4
    if tone:
        a = a * [float(t) for t in tone.split(",")]
    a = Image.fromarray(np.clip(a, 0, 255).astype("uint8"))
    page = layout.page(a, (150, 115, 95))
    return page


def relief(page, scalp, beard):
    """Normals from the shading of the scan at half size, with the two growths in blue and alpha."""
    from PIL import Image, ImageFilter
    grey = page.convert("L").resize((PAGE[0] // 2, PAGE[1] // 2), Image.LANCZOS)
    blur = lambda r: np.asarray(grey.filter(ImageFilter.GaussianBlur(r)), float)
    mean = blur(9)
    # Lines and pores are darker than what is round them. Stubble on the scan is not relief.
    h = (blur(.6) - blur(3)) * 1.0 + (blur(1.5) - mean) * 1.4
    h = h / np.maximum(mean, 24) * (1 - .85 * scalp)
    rng = np.random.default_rng(5)
    pores = np.asarray(Image.fromarray((rng.random(h.shape) * 255).astype("uint8")).filter(ImageFilter.GaussianBlur(.9)), float) / 255 - .5
    h = h + pores * .05
    dv, du = np.gradient(h)
    n = np.stack([-du * 3.2, -dv * 3.2], -1)
    size = np.linalg.norm(n, axis=-1, keepdims=True)
    n = n / np.maximum(size / .75, 1)
    out = np.stack([n[..., 0] * .5 + .5, n[..., 1] * .5 + .5, scalp, beard], -1)
    return Image.fromarray(np.clip(out * 255, 0, 255).astype("uint8"), "RGBA")


def eyes(body):
    """Two balls with their fronts forward; uv is the place on the front, in radii from the middle."""
    out = []
    for s in "lr":
        g = body.groups[f"helper-{s}-eye"]
        shell = body.at[g]
        lo, hi = shell.min(0), shell.max(0)
        c, r = (lo + hi) / 2, (hi - lo).max() / 2
        rings, sides = 9, 20
        at, uv, faces = [], [], []
        for i in range(rings + 1):
            a = i / rings * 1.75
            for q in range(sides):
                b = 2 * math.pi * q / sides
                d = np.array([math.sin(a) * math.cos(b), -math.cos(a), math.sin(a) * math.sin(b)])
                # The cornea stands out a little.
                bulge = 1 + .035 * math.exp(-(a / .42) ** 4)
                at.append(c + d * r * bulge * .985)
                uv.append((math.sin(a) * math.cos(b) if a < 1.57 else 1.5 * math.cos(b), math.sin(a) * math.sin(b) if a < 1.57 else 1.5 * math.sin(b)))
        for i in range(rings):
            for q in range(sides):
                n = (q + 1) % sides
                faces.append((i * sides + q, i * sides + n, (i + 1) * sides + n, (i + 1) * sides + q))
        w = np.zeros((len(at), len(BONES)))
        w[:, B["eye_" + s]] = 1
        eye = Part(np.array(at), faces, w, np.array(uv), EYE, AS_IS)
        ids = np.nonzero(g)[0]
        eye.src = np.full(len(at), ids[np.argmin(((shell - c) ** 2).sum(1))])
        eye.normal = (eye.at - c) / np.linalg.norm(eye.at - c, axis=1, keepdims=True)
        t = eye.triangles()
        if (np.cross(eye.at[t[:, 1]] - eye.at[t[:, 0]], eye.at[t[:, 2]] - eye.at[t[:, 0]]) * eye.normal[t[:, 0]]).sum() < 0:
            eye.faces = [f[::-1] for f in eye.faces]
        out.append(eye)
    return out


def teeth(body):
    """The upper row, seen only when somebody speaks."""
    g = body.groups["helper-upper-teeth"]
    faces = [f for f in body.faces if all(g[v] for v in f)]
    p = Part(body.at, faces, body.weights, None, PLAIN, WHITE)
    p.src = np.arange(len(body.at))
    p = p.keep(faces)
    p.weights[:] = 0
    p.weights[:, B["head"]] = 1
    p.shade[:] = .55
    return p
