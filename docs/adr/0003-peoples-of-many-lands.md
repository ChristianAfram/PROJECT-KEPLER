# ADR 0003: peoples of many lands

Status: accepted (the human asked for it and lifted the scope list in writing, 23 and 24 December 2026)

## Context
The human wants people in different places, desert, woods and snow, who each grow into a civilisation
of their own. Today climate, crop, map and settlement are constants of one temperate valley.

## Decision (milestone 2, after the realistic look)
1. A world is founded in a `Land`: valley, desert, woods or snow. A land is data: climate, terrain and
   livelihoods (oasis gardens and dates; hunting, honey and timber; herds and fish). The same systems run on it.
2. Customs are simulated, not painted on: when people gather, how large households are, what they store,
   how they share. Each custom changes by an event that cites what caused it, such as a famine or a flood.
3. Then the four lands share one world and one clock. People, food, money and customs move between them
   by caravans that take days, through the ledgers, as events in both places.
4. The viewer has one folder of assets and one set of cuts per people (`scripts/people.py`), and its own houses and plants.

## Gates, fixed now
- L1: G1 to G8 pass in every land. L2: after 100 years no two lands share the same set of customs, and
  `why` walks from every custom to weather, land or a command. L3: nothing is lost or made on the road.
- L4: an existing valley world of seed 7 keeps its state hash through step 1.
