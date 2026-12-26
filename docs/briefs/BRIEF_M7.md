# KEPLER milestone 7, the world: what every agent needs to know

Read `/home/user/wt/BRIEF_M5.md` first (it points to the laws, rules and report format), then `docs/PLAN.md`,
`docs/adr/0006-a-planet-of-gods.md` and "Milestone 7" in `docs/GATES.md`. A gate's limit is never moved. The machine is shared:
2 build jobs, 2 test threads, `--release`, own tests while writing, the whole crate once at the end.

## One design for 2.0 and 2.2
- The land is a whole round planet from the start, made up from a seed. 2.0 uses one continent of it, 2.2 all of it. Nothing is built twice.
- `kepler-sim/src/planet/` is pure and deterministic: no floats that differ between runs (same platform), no unordered iteration.
- **Cells**: about 40,000 of near equal area on the sphere (subdivided icosahedron), each with id, centre as unit vector, neighbours in
  fixed order. Everything else is arrays by cell: height (m), plate, sea, lake, temperature and rain by season, wind,
  river flow and the cell it drains to, soil, plant cover.
- **From cells to today's four lands**: each land cell gets a `Homeland` (valley, desert, woods, snow) and a `Site` score: water, soil,
  wood, harbour, river crossing. A settlement stands on a site; several may share a cell, with fixed distance between them.
- **From cells to the ground under one village**: `Planet::ground(site) -> Ground` gives height and slope, river course and size, coast,
  so that the viewer can draw the real place later. Today's valley stays the picture of the first village.
- **Peoples** begin as today: four first villages, one in each kind of land, on one continent if it has all four, else nearest by land.
- **Settlements** are `Full(World)` or `Coarse(Counts)` (`coarse.rs`, branch `kepler/engine`). Which is full is a logged command.
- **Founding**: a village sends out founders because of something (hunger, no free plot, feud, faith, a dream of a god). The new village
  cites it. Founders, food, silver, seed and beasts leave the mother's books and enter the new ones.
- **Roads** grow where people walk: days of travel follow height, water and what is built.

## Order of work
1. Geography (W1), needs nothing else. 2. The world of settlements (W2, W4), needs the engine's E3. 3. Trade and roads (W6), towns (W5).
4. The view from the world to the street (W7), can begin once geography stands. 5. Speed with everything on (W3).
