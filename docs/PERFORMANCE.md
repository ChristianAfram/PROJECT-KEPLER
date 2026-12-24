# Performance

## Measured here (cloud container, 4 vCPU Xeon 2.3 GHz, no GPU)

| What | Target | Measured |
|---|---|---|
| 100 years headless, release (G5) | under 60 s | 5.5 s |
| 600 frames on software Vulkan (V2) | no panic | see `PROGRESS.md` |

Software rendering says nothing about a real GPU. Both checks below need the player's machine.

## H1: 60 fps at 1080p, under 4 GB VRAM, under 6 GB RAM (needs-human)

    cargo build --release -p kepler-view
    ./target/release/kepler-view --width 1920 --height 1080 --years 5 --hour 10 --speed 25 --frames 3600
    ./target/release/kepler-view --width 1920 --height 1080 --years 5 --hour 10 --speed 25 --frames 3600 --from valley

These run with `--quality auto` (also `low`, `medium`, `high`, `ultra`; F5 in the window); the
log says which level they ended on. Add `--quality ultra` to measure the full picture, and
`--land desert`, `--land woods` or `--land snow` to start in another land: all four have to pass.
The last log lines give the average and the slowest frames, and which passes cost the GPU most. Pass: at least 60 fps on average and
99 % within 16.7 ms, both times. While it runs, in a second terminal (Fedora):

    grep VmHWM /proc/$(pgrep kepler-view)/status             # peak RAM in kB, pass under 6000000
    cat /sys/class/drm/card*/device/mem_info_vram_used       # bytes, pass under 4000000000

The VRAM figure covers the whole machine: read it before starting too, and subtract.
On Windows use the Task Manager columns "Memory" and "Dedicated GPU memory".

And the sim on the target CPU (G5), pass under 60 s:

    cargo run --release -p kepler-cli -- bench --years 100

## H2: it feels alive for ten minutes (needs-human)

    ./target/release/kepler-view --years 5 --hour 6 --speed 5      # or found a world in the game itself

Touch nothing for ten minutes: about two days pass. Then ask yourself:
1. Could you tell what time of day it was without reading the clock?
2. Did you find yourself following one person, and did what they did make sense?
3. Did anything look broken, frozen or repeated in a way that spoiled it?

Write the answers under this line, with the measured numbers from H1.
