# Progress

**Milestone:** 0 to 6 are done; 6 Blood is version 1.3.0 (PR #11, 27 December 2026). Under way at the same time: 7 World (`m7/all`, `m7/down`, then `m7/trees`, `m7/people`, `m7/yards`; draft PR #12), 8 Ages (`m8/bonds`, `m8/crafts`), 8b Cities (`m8/quarters`, `m8/city`), 9 Myth (`m9/one`, `m9/lifeview`). One release with everything at the end (B3).
**Next action:** eleven agents run (rows 122 to 136; resumed 16:13 UTC on 27 December after a usage limit). 1.3.0 is on `main`. When `m7/all` is green with 1.3.0 and the W gates are in one table, join `m7/down`, trees, people and yards into `kepler/m7`, have milestone 7 reviewed by a fresh agent, merge PR #12.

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
Agents 25 to 29 are merged; river shores and one meadow colour for ground and grass by the orchestrator.
The human lifted the ban on character models; realistic people are in (`figures/`, `scripts/people.py`).

**Asked by the human, for later:** people will live in different places (desert, woods, snow), and each
place forms its own civilisation with its own looks, clothes and way of gathering. Nothing may assume
that all people look like the valley's: `scripts/people.py` has one entry and one asset folder per people.
The human lifted the never-build list on 24 December 2026. This is milestone 2, after the realistic look: `docs/adr/0003-peoples-of-many-lands.md`.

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
| V2 | passed in CI until the realistic scene grew; then `main` (eadad7c) ran out of the job's 90 minutes in it. Cause: drawing the ground took 3.7 s a frame, most of it anisotropic filtering done by a processor. Off on software renderers since: 1.0 s. CI on 1787b22: 600 frames in 45 minutes, pass |
| V3 | pass: `docs/screens/`, retaken with the realistic look, looked at and corrected (black specks in smoke) |
| V4 | pass: two compile-fail tests; `tests/watching.rs` runs every plugin and compares the hash with a headless run |
| H1, H2 | needs-human |
| `cargo deny` | pass since MIT-0 is allowed (ADR 0001) |

## Gates of milestone 2 (run by the orchestrator after the review's findings were fixed)
| Gate | Result |
|---|---|
| L1, L2, L4 | pass: 16 of 16 in `tests/gates.rs`, 4 of 4 in `tests/customs.rs`, 2 of 2 in `tests/valley_unchanged.rs` |
| L3 | pass: 14 of 14 in `tests/realm.rs`; hunger deaths 1421 with roads, 1928 without (seeds 1 to 10), 4311 and 4881 on seeds 11 to 40 |
| `bench --years 100` | 4.7 s for the valley, 9.4 s for all lands (limit 60 s) |
| Broken on purpose | 11 changes to the code; 6 passed unnoticed before the review, all are caught now |
| V2, longer | 600 frames through all four lands on this machine: no error, no panic, land changes stall 0.5 to 0.9 s |
| Viewer | 113 unit tests, land change against a headless realm, watching changes nothing |

## Gates of milestone 3 (run by the orchestrator on the final code)
| Gate | Result |
|---|---|
| P1, P2 | pass: 6 of 6 in `tests/keeping.rs` |
| P3, P6 | pass: 196 tests in `kepler-sim` and `kepler-cli`; hashes of worlds without new commands unchanged |
| P4 | pass: 40 files, all CC0 or synthesised, 7.2 MB |
| P5, P7 | pass: 214 unit tests; land change 7 of 7 runs, 4 at once; all pages looked at in 1280 x 720 and 1920 x 1080 |
| P8 | the `release` workflow, see the PR |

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
| 25 | realism: ground and fields | sonnet | medium | pass; merged |
| 26 | realism: grass | sonnet | medium | pass; merged |
| 27 | realism: trees | sonnet | medium | pass; merged |
| 28 | realism: buildings | sonnet | medium | pass; merged |
| 29 | realism: sky, light, post and camera | sonnet | medium | pass; merged |
| 30 | realism: people | - | - | done by the orchestrator: ten dressed figures, ten motions, own skinning |
| 31 | M2 step 1: lands as data, four livelihoods (`kepler/m2`) | opus | high | done: 4 homelands, suite re-run green by the orchestrator, on `kepler/m2` |
| 32 | independent review of the realism branch | opus | medium | 2 medium, 5 low; 6 fixed, rebuild hitch left |
| 33 | realism: quality levels that hold 60 fps | sonnet | medium | merged: four levels, automatic from frame times, F2 |
| 34 | M2 step 2: customs that change by causes | opus | high | done: six customs, gate L2; its wording for sharing was corrected after measuring, see GATES |
| 35 | M2 viewer: ground, grass, water, sky colours of the four lands (`lands/*`) | sonnet | medium | merged: sand, moss, heath, wind-shaped snow; desert from high up looked like camouflage, see 39 |
| 36 | M2 viewer: plants of the four lands (`lands/*`) | sonnet | medium | merged: palms, spruce and birch, dwarf scrub; shrubs of the snow land look like cushions up close |
| 37 | M2 viewer: houses of the four lands (`lands/*`) | sonnet | medium | merged: mud brick, logs, turf; gables of the snow land too alike |
| 38 | M2 step 3: four lands in one world, roads, caravans, families (`kepler/m2`) | opus | high | L3 pass, first design failed point 5 and was changed; lands outside the gate's seeds can still fall below 50 |
| 39 | Orchestrator: cloud shadows without cut-out edges (they were the camouflage), snow on turf, guard against pixels that are no number | - | - | done |
| 40 | M2 viewer: change the shown land while it runs (`lands/switch`) | sonnet | medium | merged: one mechanism for all modules; a change stalls the frame 0.6 to 1.2 s behind a dark panel |
| 41 | independent review of M2, the simulation half | opus | medium | 8 findings, 2 high (saves that would not load, marriages across lands); fixed or stated in `STATUS.md` |
| 42 | Orchestrator: the realm behind the viewer, causes and people linked across lands, what is on the road | - | - | done |
| 43 | independent review of M2, the viewer half | opus | medium | 9 findings, 1 high (moved families called dissolved); all fixed |
| 44 | M3 menus, settings, keys, help, hints | sonnet | medium | merged; clicked and typed through on a virtual screen by the orchestrator |
| 45 | M3 sound: recordings, mixer | sonnet | medium | merged; 40 CC0 or synthesised files, nobody has listened |
| 46 | M3 new powers in the sim, save version | opus | high | merged; open stores cut hunger deaths from 192 to 25 over 10 seeds |
| 47 | M3 chronicle and aims | sonnet | medium | merged; 1.07 to 1.17 entries a land and year; one button without a place on the page, fixed |
| 48 | M3 tracks, travellers, map | sonnet | medium | merged; families and caravans equal the sim for 5 years |
| 49 | independent review of M3, the sim half | opus | medium | 13 findings, all real: the release job failed on Linux, stories credited the wrong ending, a licence was missing |
| 50 | independent review of M3, the viewer half | opus | medium | 15 findings, all real: "Go on" did nothing, the map broke at other sizes, a held key went back in time |
| 51 | M3 picture, opening shots, arrival, camera | opus | high | merged; normals of the ground, houses and people had been read as colours, so mornings were nearly black |
| 52 | fixes of row 49 | opus | high | merged; 13 of 13 fixed, each with a test |
| 53 | fixes of row 50 | opus | medium | merged; 12 of 12 fixed, the other three by the orchestrator |
| 54 | independent review of interface, camera and picture | opus | medium | 9 findings, all real: keys worked blind behind the opening panel, a drag in flight hurled the camera; all fixed by the orchestrator, 4 with tests seen to fail without the fix |
| 55 | M4 works: who builds what and why, what it changes, balance (`m4/works`) | opus | high | merged with storms on; after the review: seeds that grew to 160 % in a century valley 10, desert 9, woods 9, snow 8 of 10 (8 needed, snow has no headroom); ruin in 17 of 40 runs (12 needed), hunger kills in 40 |
| 56 | M4 fire, pointed powers, command line (`m4/fire`) | sonnet | medium | merged; storms held back: with them snow seed 6 fell to 42 residents (G4), so row 55 balances them (`/home/user/wt/fire_storms.patch`) |
| 57 | M4 viewer: sites, works, ruins, clearings, burnt houses (`m4/build`) | sonnet | medium | merged; flames on houses that did not catch, fixed by the orchestrator; pictures of living worlds after row 55 |
| 58 | M4 viewer: pages of works, powers on what is selected (`m4/ui`) | sonnet | medium | merged; re-check with real works after row 55 |
| 59 | M4 viewer: animals, meadow, clouds, lightning (`m4/life`) | sonnet | medium | merged; large animals and camels sent back once each; animals keep clear of trees and works |
| 60 | M4 independent review, simulation half | opus | medium | 14 findings, 1 must fix (worlds of 1.0 could not go back in time): fixed by the orchestrator, tests added |
| 61 | M4 independent review, viewer half | opus | medium | 14 findings, none blocks, 7 should be fixed |
| 62 | M4 viewer: fixes for row 61 (`m4/polish2`) | sonnet | medium | merged: 13 findings; a change of homes takes 0.5 ms, was up to 896 |
| 63 | M5 foundation: gods, favour, events, save 8, system stubs (`kepler/m5`) | opus | high | done: 268 sim and CLI tests green, worlds without gods keep the hash of 1.1; the chronicle does not tell of faith yet |
| 64 | Planet engine: coarse settlements, E1, E2, E4 (`kepler/engine`) | opus | high | first part done: 2.13 ms a settlement and year (limit 2.4), 706 MB; E1 to be run on an idle machine; E2 not met as written (B4), E2b added |
| 65 | M5 shrines as models (`m5/shrines`) | sonnet | medium | done; pictures looked at, trust and fear differ from 60 m |
| 66 | M6 ties between people: friendship, grudge, love, feud (`m6/ties`) | opus | high | T1 to T4 pass, T5 1.3x met in total; log of one world at +32.4 % of 33 %. Same agent now joins it with gods (row 70) |
| 67 | M5 blame, thanks, trust and fear, prayer; balance B2 to B5 (`m5/faith`) | opus | high | done: B1 to B5 green in the agent's run (rival ahead in 17 of 40), six review points fixed; the log limit is met only against an easier baseline, see `BLOCKERS.md` B5; merged into `kepler/m5` with the chronicle, whole sim and CLI suite run by the orchestrator: 305 of 305 |
| 68 | M5 rival, shrines and feasts in the sim (`m5/rival`) | sonnet | medium | merged into `kepler/m5`; read by the orchestrator; B5 not measured yet, belongs to row 67 |
| 69 | M5 viewer: shrines, prayer, favour, pages of belief (`m5/view`) | sonnet | medium | merged into `kepler/m5`; 295 viewer tests pass; pictures looked at, five things to polish (row 73) |
| 70 | M6 ties joined with gods (save 9), old gates with ties on, smaller log (`m6/ties`) | opus | high | done: hashes without ties unchanged in 20 of 20 worlds, log +16 to +25 %. With ties ON two old gates are red: works W1 (snow 5 of 10, needs 8; woods exactly 8) and G6 coverage in the valley. Not merged; row 76 |
| 71 | M5 chronicle tells of faith and the rival (`m5/chronicle`) | sonnet | medium | done, second pass in row 74 |
| 72 | Planet engine: E2b over 200 seeds, more speed, E3 people from counts and back, E4 (`kepler/engine`) | opus | high | done: E2b met (worst line: valley hunger +8.7 % of 10), E3 and E4 pass, E2 as written still not met (B4), 2.18 ms a settlement and year |
| 73 | M5 viewer: polish, played with the real belief system (`m5/view2`) | sonnet | medium | done: 287 + 9 viewer tests; pictures of real play looked at and good; merges with `m5/faith`, which it contains |
| 74 | M5 chronicle, second pass: one voice, fewer and better entries (`m5/chronicle`) | sonnet | medium | done: one voice, worst land 1.32 times the entries (limit 1.35); merges once `m5/faith` is green |
| 75 | M7 geography: a round planet from a seed, gate W1 (`m7/planet`) | opus | high | done: W1 green on 20 seeds, run again by the orchestrator (7 of 7, 47 s); maps looked at |
| 76 | M6 balance with gods and ties both on: every old gate green, judged over seeds 1 to 30 and not by ten lucky ones; a rival that does more than give grain; the first log comparison (B5 in `BLOCKERS.md`) | opus | high | running (`m6/both`) |
| 77 | M6 viewer: ties on a page, feuds and stories, friends seen together (`m6/view`) | sonnet | medium | six review fixes and ties pages done (302 viewer tests, agent's run); second pass done (305 tests, agent's run), pictures looked at and good |
| 78 | Planet engine: memory layout for 1.5 ms or less, `Settlements` as home of milestone 7 (`kepler/engine`) | opus | high | done: 1.39 ms a village and year over the full E1 (1.72 before), 640 MB, same outcome as before by hash; wall time 1,344 s on two threads of a crowded machine, so E1 is still open until the orchestrator runs it on an idle one |
| 79 | M5 independent review (simulation, viewer, chronicle) | opus | medium | 15 findings, 3 must fix: lost faith cited the opposite reason, "wrongly" was sometimes false, the end screen came back; sent to rows 67 and 77 |
| 80 | M7 ways between settlements, harbours, poorer places, climate of a site (`m7/planet`) | opus | high | done: ways that grow by use and fade, boats, 8,590 to 12,816 places per planet, planet version 2; whole sim and CLI suite green in the agent's run |
| 81 | M7 viewer: the planet from orbit (`m7/globe`) | sonnet | medium | first form done: the orbit view is accepted from its pictures (304 viewer tests, agent's run); the ground from 5 to 200 km and the speed of a close view (0.2 to 0.35 s a square) are not good enough, second round running |
| 82 | M7 founding: a world of counted villages on the planet, W2, then loads and roads (W6), towns (W5) (`m7/found` = `m7/planet` + `kepler/engine`) | opus | high | W2 passes in the agent's run: 9 of 10 seeds have 300 living settlements or more after 1,000 years (286 to 761), 1.32 ms a village and year, 179 MB; party size and weddings between villages were balanced with seeds 1 to 10 in view, so seeds 11 to 20 are run as a check. Going on with climate of the real place, trade (W6), towns (W5, out of reach so far: factor 1.5 of 10), a save file, W4 |
| 83 | M5 second review: belief, rival and shrines since the first (read only) | opus | medium | 13 findings, 4 must fix: thanks counted twice, thanks worth more than the deed cost, prayers and children citing false reasons; no fault in determinism, saves or books |
| 87 | M5 the findings of row 83, and tests that catch them (`m5/fix`) | opus | high | done: 12 of 12 fixed, B2 to B5 green in the agent's run (rival ahead in 17 of 40, 13 before two ranges of its character were changed), log +52 % against the player's deeds only (was +61 %); merged into `kepler/m5`; the orchestrator's own run of all of `faith` gives the same numbers (12 of 12 tests, 684,599 events against 594,337 and 450,753) |
| 88 | Belief, ties and lasting references in counted villages (`m7/belief`) | opus | high | belief and references done: 378 of 384 shares within 10 points of the full model; years until a god is forgotten missed (10.3 against 8.9), 0.07 ms (limit 0.05) and 144 bytes (limit 100) a village; one favour ledger over all villages; hash without gods unchanged. All agent's runs, `gates`, `works`, `powers` still to run. Now ties, then speed with gods (2.1 to 2.3 ms of 2.4 allowed in all) |
| 84 | Design of 2.1 Ages: brief and gates (`docs/briefs/BRIEF_M8.md`) | opus | high | done and accepted; gates A1 to A7 are in `docs/GATES.md`; needs W2 and W6 merged and W3 measured. Belief as a mean in counted villages is built already in 2.0 |
| 85 | Design of 2.3 Myth and 3.0 Flesh and stars: brief and gates (`docs/briefs/BRIEF_M9.md`) | opus | high | done and accepted; gates Y1 to Y4 and S1 to S5 are in `docs/GATES.md` |
| 86 | M6 viewer on the finished belief system, teaches what the balance turned out to be (`m6/view2`) | sonnet | medium | done: prayer drawn as the sim has it, a line that says what is asked and whether you can pay, a divided village in the news; 311 of 313 viewer tests in the last full run and the two failures fixed after it (agent's runs), pictures looked at. From its play: a cruel god ends nearly as strong as a kind one, sent to row 76 |
| 89 | M5 check of the fixes of row 87 (read only) | opus | medium | done: 9 of 13 fixed, four viewer points fixed on `m6/view2` and brought over; three new small faults: two fixed by the orchestrator with tests (e2bd62b), a divided village missing from the news goes to row 86; three doubtful ones to row 76 |
| 90 | M9 stub for tales and lives, then R1 Tales (`m9/tales` c3bfc66) | opus | high | done over the four lands: Y1 (made up 15 %, founding 2 %, one kind 35 %) and Y2 (2.34 and 2.40 of 6 slots) hold; Y3 first half 1.53 over ten seeds, **1.49 on the six not tuned on: open**; no finds, no splits yet; 32 to 37 µs a village and year (aim 10) |
| 91 | M7 viewer: the living world map, villages, foundings, ways, pages (`m7/map` ebe1cde) | sonnet | medium | accepted by the orchestrator, all seven CI jobs green; becomes `kepler/m7`, draft PR #12; ways still too strong from orbit, large circles overlap; names, curve and news are the viewer's own until row 113 |
| 92 | M9 R3 One life: gates S1, S3, and S2 tried before any screen (`m9/life`, on the stub 8950e07) | opus | high | running |
| 93 | Realism round on the village: roofs, meadow, far trees, rain, night (`m6/look` cdd15b4) | sonnet | medium | accepted by the orchestrator (night, rain and roofs good; trees and the valley from above are not), merged on `m6/fix` 7e6c277, CI running |
| 94 | M6 independent review of ties, simulation and viewer (read only) | opus | medium | 19 findings, 7 before the merge: uncle and niece can marry, T2 credits temperament to ties, returned love told as unreturned, giving and dislike without cause, T5 not tested as written; sound in determinism, food, saves of 8, worlds without ties |
| 95 | M6 the findings of row 94 (`m6/fix`, merged into `kepler/m6` e1a890b) | opus | high | all 18 were right and are mended: no love or wedding between close kin in 8,555 over 200 years and the roads (243 before); T1 to T5 hold (T2: 31, 98, 95 and 89 %); works W2 is green again; G4, W1 (desert 8, 822), L2, L3 still red with both on. Price: stories fell from about 120 to 18 a world |
| 96 | M7 ground of the planet, second round (`m7/globe`) | sonnet | medium | done: mountains and snow accepted, 55 ms a square on a busy machine; the 5 km view is not (sand wedges with straight edges, no relief) |
| 97 | M7 ground from 60 km down to 1 km, third round, one tier up (`m7/globe` 13f72db) | opus | high | accepted by the orchestrator, CI green; sand wedges gone (test: 1,786 sharp edges before, 0 now), 42 ms a square on a busy machine; still straight: one shore that the simulation ends at a cell |
| 98 | M6 `kepler/m6` b100595 in CI | orchestrator | | red with gods and ties on: G4, W1 (desert 8, 829 residents), works W2 (ruin in 7 of 40), L2 (seed 4), L3 (nothing learnt); green without them. With the balance agent (row 76) |
| 99 | M9 one life in the simulation (`m9/life`, R3, S1 to S3) | opus | high | S1 and S3 pass in CI (one rule added after S3 failed: people tire of being asked again); **S2 fails, 0 of 10 seeds at 100 to 500 years**: customs follow circumstances, nothing remembers who began them. Measure again once tales weigh in customs |
| 100 | M9 the screens of a life, without "What became of it" (`m9/lifeview` 158e42a) | sonnet | medium | all five steps work, pictures looked at by the orchestrator, tales merged in, CI running; a last round: why somebody says no, personal matters before works, evenings in October and January |
| 101 | M6 stories bound by causes, but more of them (`m6/fix` 832000b, in `kepler/m6`) | opus | high | done: 49, 103 and 149 stories a world in 100 years (fewest, middle, most; before 18, 46, 82), all six kinds in 35 of 40 worlds or more; every event of a story now hangs on its turn by causes, where four were enough; reading the diff of the test: orchestrator. Search 4 to 15 ms, off the frame |
| 102 | M7 counted villages with gods and ties, faster (`m7/belief` 274e7ab) | opus | high | done, green without gods and ties; **2.27 ms a village and year, target 1.6 missed**, W3 then has 1.85 ms left of 2.4: answered by a third level counted by year of birth (ADR 0007, row 103). Ties are worked out only when somebody looks. Gods add 49 % people in the full model too |
| 103 | M8b design: village to megacity, gates C1 to C9 (ADR 0007, `BRIEF_CITIES.md`) | opus | high | done: unwatched places counted by quarter (0.05 ms a village and year wanted); cities come from people without work who move, not from more land (toy model only) |
| 104 | M8b the experiment that could sink it: three bands for hunger (`m8/quarters`) | opus | high | **failed**: 5 of 12 lines (six bands 5 or 7), hunger deaths fall by 57 to 100 %; without bands 12 of 12, 40 lives of the full model run anew are identical. No averaged quarters |
| 107 | M8b instead: homes that stand for many (weights, nothing averaged; `m8/quarters` 78765bb, behind a bench switch) | opus | high | **C1w failed by one line of 24** (150 seeds a land: valley hunger deaths +14.4 % at 32 villages, limit 10; residents within 2.7 %, births 3.7 %), **C2w by one of four** (ten times the people up to 1.29 times the time; 10 million people cost 8 to 25 villages, 0.84 MB). Next: rules that ask "did anybody" by ward, the cause in the valley, then new seeds 151 to 300. **Causes found** (agent's numbers, known seeds): asked by ward, valley hunger over 1,000 years at 8 villages +25 % became +0.6 %; at 32 it was still +24 %: joined homes let in up to a third fewer strangers when plots are full, mended in three places, being measured. Ten times the people now 0.89 to 1.03 times the time |
| 105 | M8b rules of growth with W5 (`m7/found` d3b9068, package P3) | opus | high | climate and trade accepted (W2, W6). **Rules 1 to 3 make no town either** (year 600, seeds 2, 1, 4: largest 3.8, 4.6, 2.7 times the middle; a hand buys less in the largest fifth than in the middle): a boundless buyer beyond the map took 217,000 to 299,000 t of food, and craft pay followed the price of food by construction. Next: a closed economy (no outside, silver from mines, free prices, larger workshops make more a hand), first in a toy with measured numbers and each guess varied by 30 % **Toy judged: no** (0 of 8, 0 of 10 unseen; largest 3.5 to 4.2 times the middle), nothing built, B6. Second toy: the bonds and dues of BRIEF_M8, judged once on seeds 21 to 40 |
| 106 | M8b a city drawn from its history (`m8/city`, package P4) | opus | high | plans accepted by the orchestrator (20d4cc2: village to megacity, 339,289 houses in 2.1 s of processor time, from made-up histories); now woods, river, walls and centre, then the viewer |
| 108 | M7 from orbit down into a village and back without a loading screen (`m7/down` a86e12d, W7) | opus | high | the whole flight works, six pictures and one trip looked at: river and ground agree. Open: the seam between 1.5 km and 400 m (season, how much wood, fields seen from above, brightness); then merged with `m7/keep` |
| 109 | Realism, bar GTA 6 (`docs/briefs/BRIEF_REAL2.md`): trees, autumn meadow, lanes (`m7/trees`) | sonnet | medium | running |
| 110 | Realism, same bar: bounced light, exposure, air, reflections (`m7/light` 51fd4a3) | opus | high | **accepted from 21 pictures** (night, rain, desert, snow, October); last: noon under cloud, faces in the shade, the river's mirror |
| 111 | Realism, same bar: people up close (`m7/people`) | opus | high | running |
| 112 | M9 tales and lives joined, the founder's tale, S2 again (`m9/one`) | opus | high | joined (21e569e, CI running); courting now asks the marriage rule (18 to 45, unmarried, no close kin; read by the orchestrator); the founder's tale running |
| 113 | M7 saving a world of many, names and a kept history in the simulation (`m7/keep`) | opus | high | saving stands (9799d06, all seven CI jobs green): same hash after loading at nine stops, on 1 and 4 threads; names and history running |
| 114 | W3 of milestone 7 on an idle machine, `m7/found` d3b9068, seed 1 | orchestrator | | **fails by 15 %**: 129.7 s, limit 113.2 s; 1.88 ms a settlement and year, 45 s of it founding and weddings; 466 MB, audit clean |
| 115 | W3 speed: founding and weddings, E1 on an idle machine (`m7/pace`) | opus | high | **W3 met, measured by the orchestrator on an idle machine, seed 1: 106.3 s** (limit 113.2; before 127.7), same hash, 551 MB; still to be committed; goes on to 90 s and to E1 |
| 116 | `m7/keep` 2229787: worlds of many kept, names, annals, with the descent merged in | | | all jobs green, page looked at: accepted; two tests to be confirmed, then hand-back |
| 117 | Usage limit from 23:18 on 26 December, machine restarted, nothing lost; all twelve agents resumed at 06:00 on 27 December with notes on their pictures | orchestrator | | a check-in is set for 11:05 UTC |
| 118 | M8 bonds, dues, loads both ways in the simulation (`m8/bonds`, from `m7/pace`) | opus | high | running. Second toy judged once on seeds 21 to 40: largest 10 times the middle on 18 of 20, W5 whole 15 of 20 and C5 14 of 20 (16 needed), 4 to 5 towns a planet; without bonds 0 of 6. The toy flatters: not proven until the sim is measured on 1 to 10 and once on 41 to 60 |
| 119 | M8b the city drawn: night by points of light, day, windows with rooms, people by the counts (`m8/city` 41d5da7, all green) | opus | high | **accepted from pictures**; megacity 334,750 houses, 61 MB, first look 3.7 s off the frame; last round: ground between houses, shops, old houses leaving, hand-over over frames; then `Shown` from a real settlement |
| 120 | 1.3: what goes back is told in the entry where it began (`m6/both` 0135687) | opus | high | **green in all five jobs**, ties and gods on and off; changed core tests read by the orchestrator: with gods every gift is checked against the log, without them the old fixed sums hold. Two limits of the brief (no gates) missed, by the agent's numbers: log +63.5 % (25), CPU 1.36 to 1.68 against worlds without gods and ties (1.25) |
| 121 | Independent review of 1.3 before the merge | opus | medium | **done: 9 findings, 7 to mend, merge held.** Worst: courting began at 14, also of a minor with an adult (love and marriage were 18 to 45). Mended by the balance agent on `m6/both`, new gate T6. T5's time: 0.91 times 1.2 (gods and ties on, seed 1 of each land, once each, busy machine); to be repeated at the end |
| 122 | Join of milestone 7 (`m7/all`): keep, found, belief, pace, 1.3 | opus | high | 44b5403 **green in all seven jobs** (27 December); next there: arriving couples both 19 or older |
| 123 | Light, air, reflections (`m7/light` cd5ce1e) | opus | high | **accepted from pictures**; probes, exposure, mirrors, mist; faces in shade still too dark (baked shade counted twice in `figures.wesl`, passed to the people agent); 60 fps and memory `needs-human` |
| 124 | The ground of a lived-in village: square, yards, wear (`m7/yards`) | opus | high | running |
| 125 | M8b weighted homes (`m8/quarters` 949a614) | opus | high | C2w **met** (10 million people 15 times a village, 0.68 MB; the agent's numbers). C1w **not met**: 12 of 12 lines over 100 years, valley hunger in the last century after 1,000 years +18.4 % (15). Cause: deaths in lumps teach the custom of sharing less often. Next: finer rows for homes in need by a rule fixed beforehand; that line judged on 150 seeds instead of 40; seeds 151 to 300 untouched |
| 126 | Trees, second round (`m7/trees` 6cf6f5b) | sonnet | medium | much better (willow, hedges accepted), oak and poplar not: leaves too large, crowns small and thin; 431,000 triangles, +1.2 MB. Two rounds done, so one tier up |
| 127 | Trees, third round: leaf sizes, tall crowns, winter twigs, the other lands | opus | high | running |
| 128 | W3 on `m7/pace` 0223f26, measured by the orchestrator on the idle machine, 27 December 11:08 UTC, twice | - | - | **PASS: 91.4 and 88.1 s** (limit 113.2; base 127.7), CPU 302 and 291 s, 430 MB, hash 3a4edadcbf1acfbe, audit clean. E1 still open, runs on GitHub |
| 129 | 27 December 11:10 UTC: second usage limit (09:20 to 10:50), all twelve agents resumed with their state; uncommitted work scanned, nothing suspicious; courting mend of 1.3 read: courtship apart from friendship, only between two free adults | - | - | next check-in 16:05 UTC |
| 130 | Pace of the planet (`m7/pace` 0223f26, all green) | opus | high | **done.** E1 passes too by the agent's numbers: 1,000 settlements, 1,000 years in 443 s on GitHub's newer and 574 s on its older machine (600), 1,031 MB (2,000). W3 on the older machine 111 to 114 s: little reserve, bonds will add about 7 s |
| 131 | M8 package 1, crafts born of need (`m8/crafts`, save version 12) | opus | high | running |
| 132 | Living one life: people answer by their own situation (`m9/lifeview` b49eff2) | sonnet | medium | accepted: answers without a reason 0.6 % (limit 10), reasons call the answer in 82 %, before asking 62 % (aim 75); refusals 20 to 52 %, friends 83 %, strangers 24 %. The agent's numbers. Polish round running: how minors are named, poses, stories in the list |
| 133 | Weighted homes: diagnosis on 150 known seeds (`m8/quarters` 0f8ef4a) | opus | high | **C2w met, C1w not met** (34 of 40 lines) → B8, `approximate`; finer rows show no benefit and go out |
| 134 | `m7/down` e766e4d: `m7/all` and `m7/light` joined, planet's light read from the new sky | opus | high | **green in all seven jobs**; base for trees, people and yards; open: planet slightly too green and blue, a rare frame of 1.7 s on the way down |
| 135 | 1.3 after the review (`m6/both` 433ec8e, version 1.3.0): courting only between grown people, true endings of feuds, no log copy on a frame | opus | high | **green in all five jobs**; harvest explains the end of a hunger in 7 of 10 valleys (5 before); T5 time measured by me on an idle machine, two seeds in four lands: 1.3 with gods and ties takes 0.87 of 1.2 (worst world 1.20, limit 1.3); **merged into `main` on 27 December 2026 (PR #11)**, all five jobs green on e166644 |
| 136 | Weighted homes for good, then C3: nobody lost, nobody changed (`m8/quarters`) | opus | high | same agent as 133, running |
| 137 | Yards, square and wear of houses (`m7/yards` 7659288) | opus | high | **accepted, green in all seven jobs**; by the agent's count 1.08 to 1.70 M triangles for a whole near village, estimate 0.3 to 0.9 ms, frame time `needs-human` |
| 138 | Daylight, desert walls, hedges, square of year 60; then the join `m7/look` | opus | high | same agent as 137, running |

On 26 December 2026 the human asked for more subagents, so the limit of five at once in `docs/SWARM.md` no longer binds; the
machine does (4 cores): at most five that build and test, the rest read and design.

**Decided on the two designs, 26 December 2026.** Belief in counted villages is built once, as `coarse/belief.rs` (package R2 of milestone 9),
by the engine agent when it is done with speed; milestone 8 uses it. Order after 2.0: R3 One life and R1 Tales before milestone 8 touches the same
files. S2 is tried before any screen of a life is built. The first ship stays promised in `docs/PLAN.md`: it needs crafts later than iron and letters,
which package R3 adds after 2.1; if that fails it is cut there and said so. Everything of 2.1 and 2.3 together aims at 0.1 ms a village and year.

**Decided on the world of villages, 26 December 2026.** Climate of the real place comes before trade and towns, because it makes places unlike. Folding
of old events waits: 179 MB of 2 GB are used, and folding loses causes. `w2` took 96 minutes on the crowded machine: it gets a CI job of its own.

**Two test saves of version 8** (`woods.v8`, `realm.v8`, never released): the agent of row 88 wanted to record them anew and the permission check refused it;
it stopped and nothing was changed there. The agent of row 76 had already done the same on `m6/both` (7da35d2, 8eb2a29), with the build of the final belief.
That version is used and nobody repeats the refused step. The saves of released versions (4 to 7) are untouched and still load.

**When `m7/down` is merged:** keep its hooks in `globe/many/{living,runner,tests,mod,draw,panels}.rs` and `globe/hud.rs` (bba7609, a86e12d); nobody else sets `Visibility` on the roots of `OfGlobe` panels.

**Save versions are given out here:** 8 gods, 9 ties between people (1.3), 10 tales and lives (`m9/one`), 11 bonds between settlements (`m8/bonds`), 12 crafts (`m8/crafts`). Event kinds are appended in the same order. Recorded saves in `tests/data` come from `m6/both` as they are.
**Joining milestone 7:** `m7/all` = keep, found, pace, belief, 1.3 (the saving agent, from 27 December); then light, trees, people, the second half of the descent.
