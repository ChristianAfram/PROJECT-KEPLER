# ADR 0002: a realistic look

Status: accepted (the human asked for it in writing, 23 December 2026)

## Context
KICKOFF.md asked for a stylised viewer without photorealism. The human saw it and rejected it: the
valley must look as realistic as possible.

## Decision
- The viewer aims at photographic realism: scanned CC0 surfaces, physically based light, real plants.
- The simulation, the gates and the five laws do not change. What the picture says must still be true.
- Scans are packed by scripts into `crates/kepler-view/assets` and committed. Nothing is fetched at run time.
- The budget stays: 60 fps at 1080p and under 4 GB of VRAM on the RX 6650 XT, which only a human can check.

## Not decided here
Character models and animation stay on the never-build list until the human lifts that item by name.
People therefore stay simple figures, in natural colours.
