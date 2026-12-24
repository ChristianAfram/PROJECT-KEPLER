#!/usr/bin/env python3
"""Builds crates/kepler-view/assets/sounds. Needs numpy and ffmpeg.

    python3 scripts/sounds.py            download the recordings and build every file
    python3 scripts/sounds.py --check    verify the built files, without network

Every recording is under CC0 1.0 on the archive.org page named here; the build
refuses one whose page no longer says so. Music and interface sounds are made
by this script and are CC0 as well.
"""
import argparse
import json
import struct
import subprocess
import sys
import tempfile
import urllib.parse
import urllib.request
import wave
from pathlib import Path

import numpy as np

OUT = Path(__file__).resolve().parent.parent / "crates/kepler-view/assets/sounds"
RATE = 44100
PAGE = "https://archive.org/details/"
CC0 = "CC0 1.0 Universal"
AGENT = {"User-Agent": "asset-fetch/1.0"}

USC = "USC Cinema and Sunset Editorial sound effect collections"
JUDY = "Nicholas A. Judy (The Designer's Choice)"
GRUSKA = "Jonáš Gruska"

# name of a source: (archive.org item, part of the file's name, author)
SOURCES = {
    "steady": ("GOLD_TAPE_55_56_Weather-Wind", "G55-13", USC),
    "trees": ("GOLD_TAPE_55_56_Weather-Wind", "G55-03", USC),
    "cold": ("GOLD_TAPE_55_56_Weather-Wind", "G56-15", USC),
    "drygust": ("GOLD_TAPE_55_56_Weather-Wind", "G56-14", USC),
    "rainlight": ("Designers-Choice-Collection-Rain", "MCU_Light", JUDY),
    "rainheavy": ("Designers-Choice-Collection-Rain", "CU_Heavy_Nicholas", JUDY),
    "thunder": ("designers-choice-complete", "MCU_Thunder, Claps, Rumbles, Distant", JUDY),
    "brook": ("Red_Library_Water_2", "R23-28", USC),
    "river": ("SSE_Library_WATER", "Gentle river", USC),
    "dawn": ("sebenina_dawn_chorus", "200528", GRUSKA),
    "forest": ("GOLD_TAPE_12_Animals", "G12-19", USC),
    "crickets": ("GOLD_TAPE_16_17_18_Ambience", "G16-07", USC),
    "evening": ("designers-choice-complete", "Crickets, Evening", JUDY),
    "walla": ("GOLD_TAPE_28_29_30_Crowds", "G30-69", USC),
    "fire": ("Red_Library_Fire", "R09-67", USC),
    "owl": ("Red_Library_Animals_Birds", "R01-27", USC),
    "call": ("Red_Library_Animals_Birds", "R30-38", USC),
    "song": ("Red_Library_Animals_Birds", "R30-35", USC),
    "crows": ("designers-choice-complete", "CU and Distant_American, Cawing", JUDY),
    "shovel": ("Red_Library_Tools", "R08-57", USC),
    "chop": ("Red_Library_Tools", "R15-10", USC),
    "axe": ("Red_Library_Tools", "R15-09", USC),
    "hammer": ("Red_Library_Tools", "R28-41", USC),
}
# Too long to fetch whole: only these seconds are asked for.
EXCERPTS = {"dawn": (915, 55)}

LOOP_DB, SINGLE_DB, MUSIC_DB = -24.0, -20.0, -23.0
PEAK_DB = -2.0


def loop(name, source, start, end, what, filters="", stereo=False):
    return dict(name=name, kind="loop", source=source, cut=(start, end), what=what,
                filters=filters, stereo=stereo)


def single(name, source, start, end, what, filters=""):
    return dict(name=name, kind="single", source=source, cut=(start, end), what=what,
                filters=filters, stereo=False)


# Old optical and tape recordings hiss; this takes the edge off.
HISS = "afftdn=nr=8:nf=-45"

SOUNDS = [
    loop("wind_open", "steady", 14, 61, "steady wind over open land"),
    loop("wind_trees", "trees", 34, 60, "wind gusting through trees"),
    loop("wind_snow", "cold", 6, 66, "cold moaning wind, for snow"),
    loop("wind_dunes", "drygust", 8, 68, "dry gusts, for sand"),
    loop("rain_light", "rainlight", 30, 68, "light rain"),
    loop("rain_heavy", "rainheavy", 44, 80, "heavy rain"),
    loop("brook", "brook", 8, 46, "a fast brook, for a low river"),
    loop("river", "river", 5, 50, "a gently flowing river"),
    loop("birds_meadow", "dawn", 5, 52, "dawn chorus in a meadow", stereo=True),
    loop("birds_woods", "forest", 30, 80, "forest birds", HISS),
    loop("crickets", "crickets", 20, 62, "crickets at night", HISS),
    loop("insects_dry", "evening", 5, 45, "thin evening crickets, for the desert", "highpass=f=1500"),
    loop("village", "walla", 8, 52, "far voices with no words to be made out",
         HISS + ",lowpass=f=1400,lowpass=f=1800"),
    loop("fire", "fire", 1, 26, "a small crackling fire"),
    single("thunder_1", "thunder", 0.8, 14.0, "distant thunder"),
    single("thunder_2", "thunder", 19.8, 34.0, "distant thunder"),
    single("thunder_3", "thunder", 40.6, 54.4, "distant thunder"),
    single("owl_1", "owl", 2.5, 5.4, "great horned owl", HISS),
    single("owl_2", "owl", 6.6, 9.35, "great horned owl", HISS),
    single("bird_1", "call", 2.7, 4.7, "a small bird calling"),
    single("bird_2", "call", 5.2, 6.7, "a small bird calling"),
    single("bird_3", "song", 1.5, 3.6, "a small bird singing"),
    single("crow_1", "crows", 9.7, 10.7, "a crow cawing"),
    single("crow_2", "crows", 22.3, 24.2, "a crow cawing"),
    single("crow_3", "crows", 31.6, 33.5, "a crow cawing"),
    single("hammer_1", "hammer", 20.0, 20.95, "hammer on metal stakes", HISS),
    single("hammer_2", "hammer", 30.4, 31.9, "hammer on metal stakes", HISS),
    single("hammer_3", "hammer", 36.6, 37.6, "hammer on metal stakes", HISS),
    single("axe_1", "chop", 5.3, 6.1, "an axe in wood", HISS),
    single("axe_2", "chop", 13.6, 14.7, "an axe in wood", HISS),
    single("axe_3", "axe", 24.55, 25.4, "an axe in wood", HISS),
    single("hoe_1", "shovel", 2.95, 3.55, "a shovel in earth"),
    single("hoe_2", "shovel", 12.95, 13.75, "a shovel in earth"),
    single("hoe_3", "shovel", 22.65, 23.45, "a shovel in earth"),
]
# Made here: name, kind, what.
MADE = [
    ("music_1", "music", "slow plucked strings, synthesised"),
    ("music_2", "music", "slow plucked strings, synthesised"),
    ("music_3", "music", "slow plucked strings, synthesised"),
    ("click", "ui", "soft click, synthesised"),
    ("notice", "ui", "soft two-note notice, synthesised"),
    ("command", "ui", "low swell for a command given, synthesised"),
]


def db(x):
    return 20 * np.log10(max(float(x), 1e-9))


def rms(x):
    return float(np.sqrt(np.mean(np.square(x))))


def fetch(url, span=None):
    head = dict(AGENT)
    if span:
        head["Range"] = f"bytes={span[0]}-{span[1]}"
    with urllib.request.urlopen(urllib.request.Request(url, headers=head), timeout=600) as r:
        return r.read()


def excerpt(url, start, seconds):
    """Part of a large WAV file, by asking for its bytes alone."""
    head = fetch(url, (0, 65535))
    at, fmt = 12, None
    while at < len(head) - 8:
        tag, size = head[at:at + 4], struct.unpack("<I", head[at + 4:at + 8])[0]
        if tag == b"fmt ":
            fmt = head[at + 8:at + 24]
        if tag == b"data":
            break
        at += 8 + size + (size & 1)
    rate, align = struct.unpack("<I", fmt[4:8])[0], struct.unpack("<H", fmt[12:14])[0]
    first = at + 8 + start * rate * align
    data = fetch(url, (first, first + seconds * rate * align - 1))
    return (b"RIFF" + struct.pack("<I", 36 + len(data)) + b"WAVEfmt " + struct.pack("<I", 16)
            + fmt + b"data" + struct.pack("<I", len(data)) + data)


def download(name, work):
    """The recording, in a new folder of its own: it is untrusted data."""
    item, part, _ = SOURCES[name]
    meta = json.loads(fetch("https://archive.org/metadata/" + item))
    licence = meta["metadata"].get("licenseurl", "")
    if "publicdomain/zero" not in licence:
        sys.exit(f"{item}: the page no longer says CC0 but '{licence}'")
    found = [f["name"] for f in meta["files"]
             if part.lower() in f["name"].lower() and f["name"].lower().endswith((".wav", ".flac"))
             and f.get("source") == "original"]
    if not found:
        sys.exit(f"{item}: no file '{part}'")
    url = f"https://archive.org/download/{item}/{urllib.parse.quote(found[0])}"
    path = Path(tempfile.mkdtemp(dir=work)) / "recording"
    path.write_bytes(excerpt(url, *EXCERPTS[name]) if name in EXCERPTS else fetch(url))
    print(f"fetched {name}: {found[0]}")
    return path


def decode(path, channels, filters=""):
    chain = "highpass=f=45:poles=2,highpass=f=45:poles=2" + ("," + filters if filters else "")
    raw = subprocess.run(
        ["ffmpeg", "-v", "error", "-protocol_whitelist", "file,pipe", "-i", str(path), "-af", chain,
         "-ac", str(channels), "-ar", str(RATE), "-f", "f32le", "-"],
        capture_output=True, check=True).stdout
    return np.frombuffer(raw, np.float32).reshape(-1, channels).astype(np.float64).copy()


def seamless(x, seconds=2.0):
    """Lay the end over the beginning, so that the last sample leads to the first."""
    n = int(seconds * RATE)
    out = x[:-n].copy()
    turn = np.linspace(0, np.pi / 2, n)[:, None]
    out[:n] = x[-n:] * np.cos(turn) + x[:n] * np.sin(turn)
    return out


def level(x, kind):
    x = x - x.mean(axis=0)
    if kind == "loop":
        target = LOOP_DB
    elif kind == "music":
        target = MUSIC_DB
    else:
        # A single is as loud as its loudest tenth of a second, not its pauses.
        n = RATE // 10
        loudest = max(rms(x[i:i + n]) for i in range(0, max(1, len(x) - n), n // 2))
        x = x * (10 ** (SINGLE_DB / 20) / loudest)
        target = None
    if target is not None:
        x = x * (10 ** (target / 20) / rms(x))
    limit = 10 ** (PEAK_DB / 20)
    knee = 0.6 * limit
    over = np.abs(x) > knee
    # Stray peaks are rounded off; the rest is left as it was.
    x[over] = np.sign(x[over]) * (knee + (limit - knee) * np.tanh((np.abs(x[over]) - knee) / (limit - knee)))
    return x


def trim(x):
    """Cut quiet ends off a single and fade what is left."""
    loud = np.flatnonzero(np.abs(x[:, 0]) > np.abs(x).max() * 0.01)
    x = x[max(0, loud[0] - RATE // 50):loud[-1] + RATE // 5].copy()
    rise, fall = RATE // 100, min(len(x) // 3, RATE // 4)
    x[:rise] *= np.linspace(0, 1, rise)[:, None]
    x[-fall:] *= np.linspace(1, 0, fall)[:, None]
    return x


def write(name, x, quality, work):
    path = work / "built.wav"
    with wave.open(str(path), "wb") as w:
        w.setnchannels(x.shape[1])
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes((np.clip(x, -1, 1) * 32767).astype("<i2").tobytes())
    subprocess.run(
        ["ffmpeg", "-v", "error", "-y", "-i", str(path), "-map_metadata", "-1", "-fflags", "+bitexact",
         "-flags:a", "+bitexact", "-c:a", "libvorbis", "-q:a", str(quality), str(OUT / f"{name}.ogg")],
        check=True)


# --- synthesis -------------------------------------------------------------

def pluck(freq, seconds, rng):
    """A plucked string: noise going round a delay line that loses its edge."""
    period = int(round(RATE / freq))
    burst = rng.uniform(-1, 1, period)
    for _ in range(3):
        burst = (burst + np.roll(burst, 1)) / 2
    out = np.zeros(int(seconds * RATE))
    out[:period] = burst - burst.mean()
    for i in range(period, len(out), period):
        prev = out[i - period:i]
        smooth = (prev + np.concatenate(([out[i - period - 1] if i > period else 0.0], prev[:-1]))) / 2
        out[i:i + period] = (0.996 * smooth)[:len(out) - i]
    return out


def reverb(x, rng, seconds=3.5, wet=0.45):
    n = int(seconds * RATE)
    tail = rng.standard_normal(n) * np.exp(-6.9 * np.arange(n) / n)
    tail = np.convolve(tail, np.ones(8) / 8, mode="same")
    tail /= np.sqrt(np.sum(tail ** 2))
    size = 1 << int(np.ceil(np.log2(len(x) + n)))
    echo = np.fft.irfft(np.fft.rfft(x, size) * np.fft.rfft(tail, size), size)[:len(x) + n]
    dry = np.concatenate((x, np.zeros(n)))
    return dry * (1 - wet) + echo * wet


def music(seed):
    rng = np.random.default_rng(seed)
    # A major pentatonic over two octaves, a different key for each piece.
    root = {1: 196.0, 2: 174.6, 3: 146.8}[seed]
    scale = [root * 2 ** (s / 12) for s in (0, 2, 4, 7, 9, 12, 14, 16, 19, 21)]
    out = np.zeros(RATE * 40)
    at, note = 0.2, 4
    while at < 34:
        note = int(np.clip(note + rng.choice([-2, -1, -1, 1, 1, 2]), 0, len(scale) - 1))
        voices = [(scale[note], 0.5)]
        if rng.random() < 0.3:
            voices.append((root / 2 * (1.0 if rng.random() < 0.6 else 1.5), 0.45))
        for freq, loud in voices:
            string = pluck(freq, 5.0, rng) * loud
            string[-RATE:] *= np.linspace(1, 0, RATE)
            start = int(at * RATE)
            end = min(len(out), start + len(string))
            out[start:end] += string[:end - start]
        at += float(rng.choice([0.9, 1.35, 1.35, 1.8, 2.7]))
    out = reverb(out, rng)
    out /= np.abs(out).max()
    # The echo dies to nothing; cut it where it can no longer be heard.
    out = out[:np.flatnonzero(np.abs(out) > 0.004)[-1]]
    out[-RATE:] *= np.linspace(1, 0, RATE)
    return out * 0.5


def made(name):
    if name.startswith("music"):
        return level(music(int(name[-1]))[:, None], "music")
    seconds = {"click": 0.06, "notice": 0.7, "command": 1.6}[name]
    t = np.arange(int(seconds * RATE)) / RATE
    if name == "click":
        x = np.sin(2 * np.pi * 900 * t) * np.exp(-t * 130) * 0.25
    elif name == "notice":
        x = np.sin(2 * np.pi * 523.25 * t) * np.exp(-t * 7)
        x += np.where(t > 0.14, np.sin(2 * np.pi * 783.99 * (t - 0.14)) * np.exp(-(t - 0.14) * 7), 0)
        x *= 0.18
    else:
        swell = np.sin(np.pi * np.clip(t / seconds, 0, 1)) ** 2
        x = sum(np.sin(2 * np.pi * f * t) * a for f, a in ((82.4, 1.0), (123.5, 0.6), (164.8, 0.3)))
        x = x * swell * 0.2
    fade = RATE // 200
    x[:fade] *= np.linspace(0, 1, fade)
    x[-fade:] *= np.linspace(1, 0, fade)
    return x[:, None]


def build_made(work):
    OUT.mkdir(parents=True, exist_ok=True)
    for name, _, _ in MADE:
        write(name, made(name), 5, work)


def build(work):
    OUT.mkdir(parents=True, exist_ok=True)
    fetched = {}
    for s in SOUNDS:
        if s["source"] not in fetched:
            fetched[s["source"]] = download(s["source"], work)
        start, end = s["cut"]
        x = decode(fetched[s["source"]], 2 if s["stereo"] else 1, s["filters"])
        x = x[int(start * RATE):int(end * RATE)]
        x = seamless(x) if s["kind"] == "loop" else trim(x)
        write(s["name"], level(x, s["kind"]), 4 if s["kind"] == "loop" else 5, work)
    build_made(work)


# --- check -----------------------------------------------------------------

def read_back(path):
    probe = subprocess.run(
        ["ffprobe", "-v", "error", "-show_entries", "stream=channels,sample_rate,codec_name", "-of", "json",
         str(path)], capture_output=True, check=True).stdout
    info = json.loads(probe)["streams"][0]
    channels = info["channels"]
    raw = subprocess.run(["ffmpeg", "-v", "error", "-i", str(path), "-f", "f32le", "-"],
                         capture_output=True, check=True).stdout
    return info, np.frombuffer(raw, np.float32).reshape(-1, channels).astype(np.float64)


def true_peak(x):
    """Peak of the wave between the samples, four times as finely."""
    worst = np.abs(x).max()
    for c in range(x.shape[1]):
        for i in range(0, len(x), 1 << 16):
            part = x[i:i + (1 << 16), c]
            fine = np.fft.irfft(np.fft.rfft(part), 4 * len(part)) * 4
            # The ends of a part ring; its samples are already counted.
            worst = max(worst, np.abs(fine[256:-256]).max(initial=0))
    return worst


def listed():
    entries = {s["name"]: (s["kind"], SOURCES[s["source"]], s["what"]) for s in SOUNDS}
    entries.update({name: (kind, None, what) for name, kind, what in MADE})
    return entries


def check():
    entries, faults, rows, total = listed(), [], [], 0
    files = sorted(OUT.glob("*"))
    for name in sorted(set(entries) - {f.stem for f in files}):
        faults.append(f"{name}: listed but not there")
    for path in files:
        total += path.stat().st_size
        if path.suffix != ".ogg" or path.stem not in entries:
            faults.append(f"{path.name}: not in the list")
            continue
        kind, source, what = entries[path.stem]
        info, x = read_back(path)
        if info["codec_name"] != "vorbis" or info["sample_rate"] != str(RATE):
            faults.append(f"{path.name}: not {RATE} Hz Ogg Vorbis")
        peak = db(true_peak(x))
        if peak >= -1:
            faults.append(f"{path.name}: true peak {peak:.1f} dBFS")
        if np.abs(x.mean(axis=0)).max() > 0.002:
            faults.append(f"{path.name}: DC offset {x.mean():.4f}")
        step = RATE // 4
        quiet = longest = 0
        for i in range(0, len(x), step):
            quiet = quiet + 1 if db(rms(x[i:i + step])) < -65 else 0
            longest = max(longest, quiet)
        if longest * 0.25 > 3:
            faults.append(f"{path.name}: {longest * 0.25:.1f} s of silence")
        seam = ""
        if kind == "loop":
            jump = np.abs(x[0] - x[-1]).max()
            usual = np.quantile(np.abs(np.diff(x, axis=0)), 0.99)
            seam = f"seam {jump / usual:.2f}"
            if jump > usual:
                faults.append(f"{path.name}: the loop jumps {jump:.4f}, usual {usual:.4f}")
        where = f"{PAGE}{source[0]}" if source else "scripts/sounds.py"
        rows.append(f"{path.name:18} {len(x) / RATE:5.1f} s  peak {peak:5.1f}  rms {db(rms(x)):5.1f}  "
                    f"{seam:9}  {CC0}  {what}  [{where}]")
    if total >= 25_000_000:
        faults.append(f"the folder holds {total} bytes, 25 MB at most")
    print("\n".join(rows))
    print(f"{len(rows)} files, {total / 1e6:.1f} MB")
    for fault in faults:
        print("FAULT", fault)
    return not faults


if __name__ == "__main__":
    ask = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ask.add_argument("--check", action="store_true", help="verify the built files, without network")
    ask.add_argument("--made", action="store_true", help="rebuild only what the script synthesises")
    args = ask.parse_args()
    if not args.check:
        with tempfile.TemporaryDirectory() as work:
            (build_made if args.made else build)(Path(work))
    sys.exit(0 if check() else 1)
