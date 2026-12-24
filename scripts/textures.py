#!/usr/bin/env python3
"""Fetch CC0 scans from Poly Haven and pack them into the viewer's texture arrays.

    python3 scripts/textures.py KTX_BINARY

Needs curl and `ktx` 4.3 from Khronos (KTX-Software). The game needs neither: the
packed files in crates/kepler-view/assets/textures are committed.
Each set becomes three KTX2 arrays with mipmaps: colour (BC7, sRGB), normal
(BC7, OpenGL) and arm (BC1: occlusion, roughness, metal).
"""
import json, os, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

SETS = {
    "ground": ["leafy_grass", "sparse_grass", "withered_grass", "forrest_ground_01", "farm_soil",
               "grass_path_3", "rock_face_03", "river_small_rocks", "snow_02", "cobblestone_floor_08",
               "aerial_grass_rock"],
    "building": ["clay_plaster", "rough_plaster_broken", "old_stone_wall", "stacked_stone_wall",
                 "weathered_planks", "medieval_wood", "reed_roof_03", "thatch_roof_angled",
                 "roof_slates_02", "clay_roof_tiles_02", "bark_brown_02", "wood_chips",
                 # Roofs of turf and walls of sun-dried mud, for the other homelands.
                 "leafy_grass", "clay_block_wall"],
}
MAPS = {"colour": ("Diffuse", "R8G8B8_SRGB", "srgb", "bc7"),
        "normal": ("nor_gl", "R8G8B8_UNORM", "linear", "bc7"),
        "arm": ("arm", "R8G8B8_UNORM", "linear", "bc1")}
OUT = Path(__file__).resolve().parent.parent / "crates/kepler-view/assets/textures"

def curl(url, to=None):
    done = subprocess.run(["curl", "-sfL", "--retry", "4", "-A", "asset-fetch/1.0", url]
                          + (["-o", str(to)] if to else []), check=True, capture_output=True)
    return done.stdout

def fetch(job):
    name, key, to = job
    files = json.loads(curl(f"https://api.polyhaven.com/files/{name}"))
    curl(files[key]["1k"]["png"]["url"], to)

def main(ktx):
    OUT.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        jobs = [(n, MAPS[m][0], tmp / f"{n}_{m}.png") for s in SETS.values() for n in s for m in MAPS]
        with ThreadPoolExecutor(8) as pool:
            list(pool.map(fetch, jobs))
        for which, names in SETS.items():
            for m, (_, fmt, tf, target) in MAPS.items():
                pngs = []
                for n in names:
                    # The scans are 16 bit with or without alpha; the compressor wants plain RGB8.
                    from PIL import Image
                    import numpy as np
                    im = Image.open(tmp / f"{n}_{m}.png")
                    if im.mode.startswith("I"):
                        im = Image.fromarray((np.asarray(im) >> 8).astype("uint8"))
                    p = tmp / f"{n}_{m}_8.png"
                    im.convert("RGB").resize((1024, 1024)).save(p)
                    pngs.append(str(p))
                raw, out = tmp / "raw.ktx2", OUT / f"{which}_{m}.ktx2"
                subprocess.run([ktx, "create", "--format", fmt, "--assign-oetf", tf,
                                "--assign-primaries", "bt709", "--generate-mipmap",
                                "--layers", str(len(names)), "--encode", "uastc", "--uastc-quality", "1",
                                *pngs, str(raw)], check=True)
                subprocess.run([ktx, "transcode", "--target", target, "--zstd", "19", str(raw), str(out)], check=True)
                print(out.name, round(out.stat().st_size / 1e6, 1), "MB", flush=True)

if __name__ == "__main__":
    main(os.path.abspath(sys.argv[1]))
