# Progress

**Milestone:** 0 is done (`kepler/m0`, PR #2). 1 is done (`kepler/m1`, PR #3), except for what `BLOCKERS.md` and the needs-human rows list.
**Next action:** none for an agent. A human decides B1, runs H1 and H2 (`docs/PERFORMANCE.md`), then merges PR #2 and PR #3 in that order. Milestone 2 is not started.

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

| Viewer: skeleton, bridge, camera, capture | done, by the orchestrator |
| Viewer: terrain, sky, crowd, time bar, village, feed, inspector, interventions | merged |
| Independent review of M1 | done: 12 findings, no crash, no change of the world by watching |
| Fix the 12 findings | done, by the orchestrator, each with a test or a picture |

## Realistic look (branch `kepler/realism`, ADR 0002)
The human rejected the stylised look on 23 December 2026 and wants realism. Core done: `scans/`
(scanned ground and building materials), `worn.rs` (lanes, square, yards and fields as a map).
Order: agents 25 to 29 in worktrees `../wt/r-*`, merge one at a time, then water, people's colours,
review, new pictures in `docs/screens/`, PR ready. People stay simple figures: character models are
on the never-build list.

## Gates (run by the orchestrator on the final M0 commit)
| Gate | Result |
|---|---|
| G1, G2, G3, G4, G4b, G6, G7, G8 | pass: 16 of 16 in `tests/gates.rs`, 11 of 11 CLI tests, 84 unit tests |
| G4 | 20 of 20 seeds inside 50..=800; lowest 68 (seed 2), highest 346 |
| G5 | 100 years in under 6 s on this machine (limit 60 s); needs-human on the Ryzen |
| Clean clone | `setup.sh`, `cargo test`, `bench`, and the seed 7 story pass |

## Gates of milestone 1
| Gate | Result |
|---|---|
| V1 | pass: zero clippy warnings on Linux; the Windows job builds the workspace in CI |
| V2 | pass: 600 frames on software Vulkan, exit code 0, in CI on every push |
| V3 | pass: `docs/screens/`, looked at and corrected (night, grass, haze) |
| V4 | pass: two compile-fail tests; `tests/watching.rs` runs every plugin and compares the hash with a headless run |
| H1, H2 | needs-human |
| `cargo deny` | red on MIT-0 only, B1 |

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
| 16 | viewer: terrain, river, fields | sonnet | medium | pass |
| 17 | viewer: sky and rain | sonnet | medium | pass; night retuned at merge |
| 18 | viewer: crowd | sonnet | medium | pass |
| 19 | viewer: time bar | sonnet | medium | pass |
| 20 | viewer: village | sonnet | medium | pass; tenancy moved into the sim at merge |
| 21 | viewer: event feed | sonnet | medium | pass |
| 22 | viewer: inspector | sonnet | medium | pass |
| 23 | viewer: interventions and what-if | sonnet | medium | pass |
| 24 | review of M1 | opus | medium | 12 findings |
| 25 | realism: ground and fields | sonnet | medium | running |
| 26 | realism: grass | sonnet | medium | running |
| 27 | realism: trees | sonnet | medium | running |
| 28 | realism: buildings | sonnet | medium | running |
| 29 | realism: sky, light, post and camera | sonnet | medium | running |
