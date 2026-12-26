# Plan: raise a world from the first campfire to the stars (ADR 0006)

You are a god who lives off belief, on a planet that remembers everything. 1000x is three leaps that multiply:
**stakes** (power is earned and can be lost), **people** (lives worth following), **world** (from 4 villages to 10,000 settlements, from 100 years to 10,000).

## Versions, each playable, published together at the end
| Version | What you can do that you could not before | Passes when |
|---|---|---|
| 1.2 Faith | Earn power from belief, be thanked or blamed rightly or wrongly, fight a rival god, lose | B1 to B7 |
| 1.3 Blood | Follow love, grudges, ambition, leaders and feuds that children inherit | 10 stories a world and century, each with its causes; feuds change votes, marriages and who shares food |
| 2.0 World | One continent: villages found villages, move and become towns; sea, rivers, roads | 1,000 settlements, 1,000 years in 10 minutes; nobody lost when you zoom |
| 2.1 Ages | Inventions born of need, cities, states, laws, trade, war, collapse | 10 seeds: no two with the same order of ages; every fall of a state has its causes |
| 2.1b Cities | Watch a village become a town, a city, a megacity or a capital, and fall again; machines, sewers, railways (ADR 0007) | C1 to C9; three bands of houses carry hunger as well as seventy homes do, tested first |
| 2.2 Planet | Orbit to face without a cut; climate, ice ages, volcanoes, species that adapt and die out | 10,000 settlements, 10,000 years in an evening; 60 fps on the target machine (`needs-human`) |
| 2.3 Myth | Religions that grew from what happened; ruins that later peoples dig up and misread | Every holy story leads back to a true event, or says that there is none |
| 3.0 Flesh and stars | Live as one person; put two histories side by side; a film of your world; the end, or the first ship | A life changes what happens 500 years on, and `why` proves it |

## Now: two tracks at once
**A. Version 1.2, Faith** (`kepler/m5`), the smallest version that is a game, in today's four lands:
- *Belief.* Each person holds trust and fear towards each god, with the event that last changed them.
- *Blame.* After good or bad fortune people ask who did it. They judge by what they saw, not by the log, so they can be wrong.
- *Favour.* Prayer, thanks and offerings fill a ledger; every power costs. No favour, no power.
- *Answers.* Shrines, feasts, prophets, and people who turn away. *Rival.* Same powers, same prices. *End.* Nobody believes for a year.

**B. The planet engine** (`kepler/engine`), a test before anything is built on it: far villages as counts by age, stores, works,
customs and belief, stepped by the month; people drawn from them when looked at. Gates E1 to E4.

| Data | Holds |
|---|---|
| `God` | name, favour (ledger), player or rival |
| `Faith` per person and god | trust, fear, the event behind each |
| `Credit` event | what happened, who is thought to have done it, by whom, and whether they are right |
| `Settlement` | id, place, `Full(World)` or `Coarse(Counts)`, neighbours |
| `Seen` command | which settlement runs in full from when |

Tools stay: Rust, Bevy, saves as now. `kepler-sim` gets `faith.rs`, `gods.rs`, `coarse.rs`; the viewer gets favour, prayers, shrines and a page
"what they believe and why".

## Risks, and what is cut
| Risk | Test | If it fails |
|---|---|---|
| Too slow | E1, before 2.0 begins | The world shrinks to what passes |
| Far places feel fake | E2, E3 | Fewer places, more detail |
| Belief is a number to feed, not a game | You play 1.2 for 20 minutes | The loop is changed before 1.3 begins |
| It cannot be won, or not lost | B4, B5 | Balance, never the gate |
| Slow on a real graphics card | H1 on your machine | Speed comes before anything new |
| Endless building | Each version passes its gates before the next is merged | The version is cut, not postponed |

**Testing.** Gates are written before the code (`docs/GATES.md`), a fresh reviewer reads every version, and you play each one.
**Launch.** One release with everything in it (the human, 25 December 2026): no downloads in between, and no work waits for GitHub.
Each version can be played from source as soon as it is merged.
**Not in it:** multiplayer, the real Earth, language models as villagers, indoor scenes before 3.0.
