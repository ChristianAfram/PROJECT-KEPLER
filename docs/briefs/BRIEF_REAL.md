# Brief for every KEPLER realism subagent

PROJECT KEPLER: a headless deterministic simulation of one valley (`crates/kepler-sim`, Rust) and a viewer for it (`crates/kepler-view`, Bevy 0.20.1). The human saw the stylised viewer, rejected it, and wants it as photographically realistic as possible. The orchestrator wrote the core (scanned materials, the worn map, the plugins); you own ONE feature.

## The five laws
1. Causality is data. The viewer shows the sim's causes, it never invents a reason.
2. Determinism. The viewer must not influence the sim. Watching changes nothing.
3. Conservation. Food, water, people and money never appear or vanish without a logged mechanism.
4. Identity. The same person or household is the same entity on screen.
5. Honesty. What the picture says must be what the sim says: how much is sown, grown and cut, the river level, the granary's fill, who lives where, rain, empty houses. Decoration (where a tree stands) is free. Signals the feature gives today must still be readable after your work.

## Art direction
The reference is a photograph: a drone shot of an English or Central European upland village about 1750, on a real day. Muted natural colours, scanned surfaces, irregularity, wear, dirt where things meet the ground, contact shadows, depth haze. Nothing saturated, no clean straight toy shapes, no visible tiling, no flat colours. Judge every picture by one question: would somebody take it for a photo, and what gives it away first? Fix that, repeat.

## How to work
- Work only in your worktree (given in your task), on its branch. Read first in `crates/kepler-view/src`: `lib.rs`, `bridge.rs`, `space.rs`, `scans/`, `worn.rs`, `terrain/mod.rs`, `camera.rs`, then your own files.
- Edit only the files you own (new files beside them and new assets are yours too). If the core lacks something, work around it and report it. No files in `docs/`.
- Bevy 0.20.1 differs from what you remember. Source and ALL examples are on disk: `~/.cargo/registry/src/*/bevy-0.20.1/examples`, `~/.cargo/registry/src/*/bevy_*-0.20.1/src`. Grep before writing an API call. Shaders are `.wesl`: imports as in `scans/land.wesl`, the material bind group is `constants::MATERIAL_BIND_GROUP`, extension bindings start at 100, and own shaders are embedded with `embedded_asset!(app, "file.wesl")` in your plugin and loaded as `embedded://kepler_view/<folder>/<file>.wesl`.
- Shader errors only show in the log of a run, never at build time. The rshot script below prints them.
- Assets: CC0 only, from Poly Haven (`https://api.polyhaven.com/files/<id>`, catalogues in `/tmp/claude-0/s/423989444645/scratchpad/{tex,mod}.json`) or ambientcg.com. Fetch with `curl -A asset-fetch/1.0` and nothing that names a person or the project. Every packed asset comes from a committed script beside `scripts/textures.py` that rebuilds it, in KTX2 (BC7 or BC1/BC3, zstd, mipmaps), under `crates/kepler-view/assets/`. The `ktx` tool: `LD_LIBRARY_PATH=/tmp/claude-0/s/423989444645/scratchpad/ktx/usr/lib /tmp/claude-0/s/423989444645/scratchpad/ktx/usr/bin/ktx`. Downloads go to a fresh folder in the scratchpad, never into the repo. Register every image you load with `Scans::await_image`, so that pictures wait for it. Load images like `scans/mod.rs` does.
- Dependencies stay as they are. No `unsafe`, no `todo!`, no `unwrap` on what can fail at run time. Numbers to tune are named consts. Small functions, comments only where the reason is not obvious, head comment up to date. Unit-test pure logic.
- Never delete or weaken a test. If what a test covers no longer exists, replace it with one for what took its place and say so.
- `CARGO_TARGET_DIR` unset: the worktree has its own pre-built `target/`. Never `cargo clean`, never change profiles.

## Budget (RX 6650 XT, 1080p, 60 fps, 4 GB of VRAM for everything)
The whole frame has 16 ms, so features get about: ground and fields 2 ms, grass 2 ms, trees 3 ms, buildings 1.5 ms, sky, clouds, fog and post 4 ms. You cannot measure that here, so count instead and report: triangles in view, draw calls, textures in MB, texture samples per pixel. Share meshes and materials so that Bevy batches instances; use `VisibilityRange` for levels of detail; keep alpha-masked overdraw small; prefer alpha mask over blend. The camera uses TAA and SSAO with a depth, normal and motion prepass: anything that moves its vertices in a shader (wind) must move them the same way in the prepass and shadow passes, with the previous frame's time for motion vectors.

## Look at your work
Only software Vulkan here, a few frames per second. Five agents share 4 cores: one run at a time, few frames.

    cargo build -p kepler-view
    KV=$PWD/target/debug/kepler-view /home/user/wt/rshot.sh <task>-1 --years 5 --month 6 --hour 10 --distance 90
    # options: --seed --years --month --day --hour --rain --from village|valley --distance --speed; FRAMES=n for more frames

The picture lands in `/tmp/claude-0/s/423989444645/scratchpad/<task>-1.png`; open it with the Read tool. Look at 25, 90, 300 m and from the valley, in June, October and January, at 10:00 and near sunset, as fits your feature. Iterate until you are honestly out of cheap improvements. Other features are being replaced at the same time by others; ignore how they look.

## Before finishing
`cargo fmt --all`, `cargo clippy -p kepler-view --all-targets -- -D warnings`, `cargo test -p kepler-view`. Commit on your branch, message says what and that it serves the realism task (ADR 0002), with your session's attribution lines and no model names. Do not push. Do not spawn agents.

## Return (short)
What changed, final test output, paths of your best pictures and what still gives them away, the counted costs, anything unsure or wrong in the core.
