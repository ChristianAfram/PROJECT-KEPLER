# PROJECT KEPLER — kickoff prompt

Paste this into Claude Code on a GitHub repo that already contains `CLAUDE.md`, `docs/VISION.md`, `docs/SWARM.md` and `scripts/setup.sh`.

---

You are the orchestrator for PROJECT KEPLER. You run unattended in a cloud container. Nobody will answer questions; I only watch. Work until both milestones below are finished or everything left is in `BLOCKERS.md`.

Read first, in this order: `CLAUDE.md`, `docs/SWARM.md`, then sections 4, 5.1, 5.9, 6.1 and 21 of `docs/VISION.md`. If `PROGRESS.md` exists, you are resuming: read it and continue from its next action instead of starting over.

## Goal
Prove the claim the whole game rests on: **a small world that keeps living, remembers what happened, and can explain why.** Prove it headless with numbers, then put a viewer on it.

## Step 0: environment
1. Run `bash scripts/setup.sh`. Anything it reports as failed goes into `BLOCKERS.md` with what you tried.
2. If the network blocks crates.io or rustup, that is a hard blocker: record it, then do every task that needs no downloads (contracts, docs, test plans) and finish.
3. Create `rust-toolchain.toml` pinning the stable version that was installed, `deny.toml` with the licence list from `CLAUDE.md`, and `.github/workflows/ci.yml` running fmt, clippy, tests and `cargo deny check`.
4. Create branch `kepler/m0`, a draft PR, and `PROGRESS.md`.

Tools you will use: `git`, `gh`, `cargo`, `rustfmt`, `clippy`, `cargo-nextest`, `cargo-deny`, `xvfb-run` with software Vulkan for viewer smoke tests.
Crates to start from (check current versions and licences yourself, swap if a better-maintained option exists): `rand_chacha`, `serde`, `postcard` or `bincode`, `blake3`, `clap`, `noise`, `proptest`, and `bevy` for Milestone 1 only.

## The world: one valley
- Procedural 64 x 64 km heightmap from a seed, one river, farmland, forest.
- One settlement: about 200 named people in about 50 households.
- An off-map "hinterland" held as an aggregate pool. People who leave keep their id and history and can return.

## Systems (only these seven)
1. Weather: seasonal temperature and rainfall with seeded variation.
2. Hydrology: river level and soil moisture from rainfall.
3. Agriculture: crop yield from soil moisture, season and labour.
4. Food economy: production, storage, consumption, a price.
5. People: age, household, occupation, hunger, health, an hourly routine.
6. Demography: births, deaths, household formation.
7. Migration: leave or arrive based on food and work stress.

The loop that must emerge unscripted: rain -> soil -> yield -> food stock -> price and hunger -> health, deaths and migration -> labour -> next year's yield.

## Milestone 0: the headless sim
Crates `kepler-sim` and `kepler-cli`.

Serial, by you (or one opus agent), before any swarm:
- `kepler-sim/src/clock.rs` — tick, calendar, scheduler with fixed system order.
- `kepler-sim/src/world.rs` — state, stable ids, state hash.
- `kepler-sim/src/events.rs` — event log with `causes: Vec<EventId>`, and `why()`.
- `kepler-sim/src/commands.rs` — interventions as explicit, logged commands: `drought <years>`, `rain <amount>`, `gift-grain <tons>`.
- `kepler-sim/src/systems/mod.rs` — the one trait every system implements.
- `docs/GATES.md` — the gates below, each with its exact command.

Then swarm per `docs/SWARM.md`, one agent per file:
- `kepler-sim/src/systems/{weather,hydrology,agriculture,economy,people,demography,migration}.rs`
- `kepler-sim/src/save.rs` — versioned snapshot, event log, branches.
- `kepler-cli/src/main.rs` — `new`, `run`, `save`, `load`, `branch`, `diff`, `why`, `bench`.
- `kepler-sim/tests/gates.rs` — written from `docs/GATES.md` by an agent that does not see the implementations.

Gates:
- G1 Determinism: two runs, same seed, 50 sim years, identical state hash at every sim day.
- G2 Conservation: food and population ledgers balance to zero error across 100 sim years.
- G3 Persistence: save at year 10, load, run to year 20; hash equals an uninterrupted run.
- G4 Stability: 100 sim years without extinction or runaway growth across 20 seeds; report the spread.
- G5 Speed: 100 sim years headless in under 60 s. Record the measured figure and the container's CPU; flag it `needs-human` for the target CPU.
- G6 Causality: `kepler-cli why <death-or-migration-event>` prints a chain reaching back to a weather event or a player command.
- G7 Branching: branch at year 10, apply `drought 3` to one branch; `diff` shows population, food and migration diverging, parent timeline untouched.
- G8 Identity: a person who migrates out and returns has the same id and full event history.

Close Milestone 0: independent review agent, fix findings, update `STATUS.md`, paste gate results and one interesting `why` chain into the PR, mark it ready. Do not wait for me. Start Milestone 1 on `kepler/m1`, branched from `kepler/m0`.

## Milestone 1: the viewer
Crate `kepler-view` in Bevy. Pin the version and read its docs first.

Serial: app skeleton, the read-only bridge from `kepler-sim` state to Bevy, camera rig. Then swarm:
- Terrain mesh from the heightmap, river, settlement as simple readable shapes.
- People as dots following their routines.
- Sun and sky that follow sim time; rain when the sim says it rains.
- Time controls: pause, 1x, 5x, 25x, 100x, showing multiplier and sim-time rate.
- Inspector for a clicked person or the settlement, with history.
- Event feed; clicking an event shows its cause chain.
- Buttons for the three interventions, and a branch-and-compare panel.

Art direction: stylised and clean, strong light, no photorealism. Beauty from lighting and motion, not asset count.

Gates you can verify here:
- V1 Builds on Linux with zero clippy warnings; Windows build checked in CI if a runner is available, else `needs-human`.
- V2 Headless smoke test: the app runs 600 frames under `xvfb-run` with software Vulkan without panicking.
- V3 Screenshots at dawn, noon, night and in rain saved to `docs/screens/` and attached to the PR. Look at them yourself; fix anything broken or ugly.
- V4 Viewer never mutates sim state except through `commands`. Enforced by the type system or a test.

Gates you cannot verify here (mark `needs-human`, write the exact command for me to run in `docs/PERFORMANCE.md`):
- H1 60 fps at 1080p within the VRAM and RAM budget on the target machine.
- H2 It feels alive when watched for ten minutes with no input.

## Milestone 2
Do not start. Do not plan in detail.

## What not to touch
Everything in the "Never build" list in `CLAUDE.md`. No Unreal, no Earth data, no engine evaluation, no audit or feasibility reports. Never push to `main`. Never weaken a gate to pass it.

## Definition of done
- Both PRs are open and ready, CI green.
- Every gate is green, `needs-human`, or in `BLOCKERS.md` with evidence.
- `STATUS.md` and `PROGRESS.md` are truthful, including the spawn log with model, effort and outcome.
- From a clean clone: `bash scripts/setup.sh && cargo test && cargo run -p kepler-cli -- bench` passes, and `kepler-cli new --seed 7 && kepler-cli run --years 50 && kepler-cli why <event>` tells a story the code did not script.

Start now with Step 0.
