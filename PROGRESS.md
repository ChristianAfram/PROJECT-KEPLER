# Progress

**Milestone:** 0 is done (branch `kepler/m0`, PR #2, ready for review). Milestone 1 is running on `kepler/m1` (PR #3).
**Next action:** see `PROGRESS.md` on `kepler/m1`.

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
| Fix the findings, strengthen G2, G6, G7 | merged; the simulated world is byte for byte the same |

## Gates (run by the orchestrator on the final M0 commit)
| Gate | Result |
|---|---|
| G1, G2, G3, G4, G4b, G6, G7, G8 | pass: 16 of 16 in `tests/gates.rs`, 11 of 11 CLI tests, 84 unit tests |
| G4 | 20 of 20 seeds inside 50..=800; lowest 68 (seed 2), highest 346 |
| G5 | 100 years in under 6 s on this machine (limit 60 s); needs-human on the Ryzen |
| Clean clone | `setup.sh`, `cargo test`, `bench`, and the seed 7 story pass |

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
| 15 | fix review findings | opus | high | pass; 3 new causality gates fail on the old code |
