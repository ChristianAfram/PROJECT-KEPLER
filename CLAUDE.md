# PROJECT KEPLER — operating rules

Always loaded. Keep under 90 lines. Vision: `docs/VISION.md` (read sections on demand). Swarm and model routing: `docs/SWARM.md`. Live state: `PROGRESS.md`.

## What we are building right now
A planet of gods, one playable version at a time (ADR 0006): `docs/PLAN.md` says what comes in which order and what is cut.
Now version 1.2, Faith, on `kepler/m5`, and the test of the planet engine on `kepler/engine`. 1.1 (ADR 0005) is done.
Not Earth. Not UE5.

## Locked decisions (change only via an ADR the human approves)
- Sim core: pure Rust crate `kepler-sim`. Zero engine, rendering or windowing dependencies.
- Viewer: Bevy, separate crate `kepler-view`, only reads sim state and sends commands.
- CLI: `kepler-cli` runs, saves, loads, branches, queries and benchmarks the sim headless.
- The sim is the source of truth. Any renderer is a replaceable client.
- Single-player, offline, no external services, no LLM calls inside the sim.

## Where this runs
- Build environment: a cloud Linux container on a GitHub repo. No GPU, no display, no human at the keyboard.
- Player's machine: Ryzen 5 5600X, RX 6650 XT 8 GB, 16 GB RAM, Vulkan, Fedora (must also build on Windows).
- Viewer budget on the player's machine: 60 fps at 1080p, under 4 GB VRAM, under 6 GB RAM.
- Anything that needs a real GPU cannot be verified here. Mark it `needs-human` in `STATUS.md`; never claim it passed.

## The five laws
1. **Causality is data.** Every event stores the ids of the events that caused it. If the sim cannot answer "why did this happen" by walking that graph, the feature is not done.
2. **Determinism.** Same seed + same commands = same state hash on the same platform. No wall-clock, no unordered iteration, no unseeded randomness in `kepler-sim`.
3. **Conservation.** Food, water, people and money never appear or vanish without a logged mechanism. A ledger test enforces it.
4. **Identity.** Every person, household and settlement has a stable id that survives save/load, level-of-detail changes and leaving the map.
5. **Honesty.** Nothing mocked is presented as simulated. `STATUS.md` lists every feature as `real`, `approximate`, `mocked`, `planned` or `needs-human`.

## Time model
- Base tick = 1 sim minute. Default speed = 1 sim hour per real minute.
- Each system declares its period in ticks (people hourly, weather hourly, economy daily, demography monthly). Only due systems run, in one fixed order.
- Speed multipliers run more ticks per frame. They never scale animation alone.
- Skipping time runs the same systems headless. Coarser models tag their events `approximate`.

## Working unattended
- Nobody answers questions. Never wait for input. Never end a turn with a question.
- `PROGRESS.md` is the memory: current milestone, task board, gate results, next action. Update it after every merged task. A fresh session must be able to resume from it alone.
- When blocked: write the blocker to `BLOCKERS.md` (what, what you tried, what you need), take the most conservative option, and move to other unblocked work.
- If you think a locked decision is wrong: write the ADR as `proposed`, do not act on it, carry on.
- A gate that fails after the escalation ladder in `docs/SWARM.md` goes to `BLOCKERS.md`; continue with gates that do not depend on it.
- Finished means: every gate is green or listed in `BLOCKERS.md`, `STATUS.md` is truthful, the PR is open.

## Git
- One branch and one PR per milestone. Merge it into `main` yourself once CI is green and the review's findings are fixed.
- Subagents work in their own git worktrees and own the files assigned to them, nothing else.
- Smallest complete change, `cargo test`, commit. Never commit red. Never delete or skip a failing test to get green.
- Commit messages say which gate or task they serve.

## Quality
- Every gate in `docs/GATES.md` is an automated test or a CLI command with a pass/fail number.
- Measure before claiming. Report the measured number even when it misses the target.
- Docs are capped: ADRs 20 lines, any other doc one page. No reports nobody asked for.
- Bevy changes fast: pin one version, read the docs for that version before writing viewer code.
- Dependencies: MIT, Apache-2.0, MIT-0, BSD, zlib, ISC, Unicode-3.0 or CC0 only, checked by `cargo deny`.

## Scope
On 24 December 2026 the human gave full control in writing: push to `main`, merge, choose tools and scope. The never-build list is gone.
The laws, the gates and honesty stay: they are how we know that it works. Build in the order of `PROGRESS.md`, one milestone at a time. Independent parts of the next may start on its own branch, but milestones merge in order.
