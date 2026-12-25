# PROJECT KEPLER

Four lands that live without you, remember what happened, and can explain why:
a valley, a desert, woods and snow, each with its own people, joined by roads.
They build because of what they live through, and grow or fall by it.

![Evening in the valley, 90 years on](docs/screens/valley.jpg)

| ![Desert](docs/screens/desert.jpg) | ![Woods](docs/screens/woods.jpg) |
|---|---|
| ![Snow](docs/screens/snow.jpg) | ![Night in the valley](docs/screens/night.jpg) |

**Play:** unpack the archive from the releases page and start `kepler`. H shows the help.
It needs a graphics card with Vulkan (Windows: or DirectX 12), 4 GB of its memory, 6 GB of RAM.

**Build:**

    bash scripts/setup.sh
    cargo test
    cargo run --release -p kepler-view                     # the game; opens on its title
    cargo run --release -p kepler-cli -- new --seed 7
    cargo run --release -p kepler-cli -- run --years 50
    cargo run --release -p kepler-cli -- why death
    cargo run --release -p kepler-view -- --years 5        # straight into a world

Rules: `CLAUDE.md`. What is real and what is not: `STATUS.md`. What must hold: `docs/GATES.md`.
