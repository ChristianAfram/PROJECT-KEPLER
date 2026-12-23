# Progress

**Milestone:** 0, the headless sim. Branch `kepler/m0`.
**Next action:** merge `task/causes` (fixes for the review), re-run every gate, put results and a `why` chain in PR #2, mark it ready. Milestone 1 runs in parallel on `kepler/m1` (PR #3).

## Environment
`scripts/setup.sh` finished clean: Rust 1.100.1, nextest, cargo-deny, Xvfb, software Vulkan. 4 vCPU Xeon 2.3 GHz, 15 GB RAM.

## Tasks
| Task | State |
|---|---|
| Core: clock, ids, dice, ledger, events, commands, people, world, sim, system trait | done |
| `docs/GATES.md`, CI, deny | done |
| Systems: weather, hydrology, agriculture, economy, people, demography, migration | merged |
| valley, narrate, save, cli | merged |
| gates.rs, balance loop | merged |
| Independent review | done: 10 findings, laws 1 and 5 broken, 2 to 4 held |
| Fix the findings, strengthen G2, G6, G7 | running, `task/causes` |

## Gates (run by the orchestrator on 77766cd)
| Gate | Result |
|---|---|
| G1, G2, G3, G4, G4b, G6, G7, G8 | pass, 12 of 12 tests in `tests/gates.rs`, 7 of 7 CLI tests |
| G4 | 20 of 20 seeds inside 50..=800; lowest 68 (seed 2), highest 346 |
| G5 | 100 years in 5.5 s on this machine (limit 60 s); needs-human on the Ryzen |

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
| 13 | balance G4, G6 | opus | high | pass; extinctions 12 of 20 to 0 |
| 14 | review of M0 | opus | medium | 10 findings |
| 15 | fix review findings | opus | high | running |
