# PROJECT KEPLER

Four lands that live without you, remember what happened, and can explain why:
a valley, a desert, woods and snow, each with its own people, joined by roads.

    bash scripts/setup.sh
    cargo test
    cargo run --release -p kepler-cli -- new --seed 7
    cargo run --release -p kepler-cli -- run --years 50
    cargo run --release -p kepler-cli -- why death
    cargo run --release -p kepler-view -- --years 5        # watch it; needs a graphics card

Rules: `CLAUDE.md`. What is real and what is not: `STATUS.md`. What must hold: `docs/GATES.md`.
