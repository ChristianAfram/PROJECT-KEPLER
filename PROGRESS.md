# Progress

**Milestone:** 0, the headless sim. Branch `kepler/m0`.
**Next action:** balance the loop until G4 and G6 pass (branch `task/balance`, which also carries `tests/gates.rs`), merge it, then the independent review.

## Environment
`scripts/setup.sh` finished clean: Rust 1.100.1, nextest, cargo-deny, Xvfb, software Vulkan. 4 vCPU Xeon 2.3 GHz, 15 GB RAM.

## Tasks
| Task | State |
|---|---|
| Core: clock, ids, dice, ledger, events, commands, people, world, sim, system trait | done |
| `docs/GATES.md`, CI, deny | done |
| Systems: weather, hydrology, agriculture, economy, people, demography, migration | merged |
| valley, narrate, save, cli | merged |
| gates.rs, written blind | done, waits on `task/gates` until green |
| Balance loop for G4, trace NoWork departures for G6 | running |
| Independent review, PR ready | waits |

## Gates (first integrated run, before balancing)
G1, G2, G3, G4b, G7, G8 pass. G4 fails: 12 of 20 seeds go extinct. G6 fails: a `NoWork` departure had no chain to weather.

## Spawn log
| # | Task | Model | Effort | Outcome |
|---|---|---|---|---|
| 1 | weather | sonnet | medium | pass |
| 2 | hydrology | sonnet | medium | pass |
| 3 | agriculture | sonnet | medium | pass; labour effect too weak, retuned in 13 |
| 4 | economy | sonnet | medium | pass |
| 5 | people | sonnet | medium | pass |
| 6 | demography | sonnet | medium | pass |
| 7 | migration | sonnet | medium | pass; one fixture fixed at merge |
| 8 | save and branches | opus | high | pass |
| 9 | valley | sonnet | medium | pass |
| 10 | gate tests, blind | sonnet | medium | pass |
| 11 | cli | sonnet | medium | pass |
| 12 | narrate | haiku | low | pass |
| 13 | balance G4, G6 | opus | high | running |
