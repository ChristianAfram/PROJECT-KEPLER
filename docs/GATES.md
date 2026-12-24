# Gates

Numbers were fixed before the systems were written. A gate is never weakened to pass it.
World files default to `world.kepler`. A year is 360 days.

## Milestone 0

| Gate | Passes when | Command |
|---|---|---|
| G1 Determinism | Two runs, same seed, 50 years: equal state hash at all 18,000 day ends. A different seed differs. | `cargo test -p kepler-sim --test gates g1` |
| G2 Conservation | 100 years with all three commands used: food, water and money ledger errors are 0 and `World::audit()` is empty at every month end. Harvests, births and deaths summed from *events* equal the ledger exactly, and the residents recounted from events (births, arrivals, returns, deaths, departures) are those of the census at every year end. Absurd amounts are cut to a maximum and never overflow. | `cargo test -p kepler-sim --test gates g2` |
| G3 Persistence | Save at year 10 to bytes, load, run to year 20: hash equals an uninterrupted run. Same with commands before and after the save. A damaged or wrong-version file is refused. | `cargo test -p kepler-sim --test gates g3` |
| G4 Stability | Seeds 1..=20, 100 years: residents stay within 50..=800 at every month end. Prints min, median and max per seed. | `cargo test -p kepler-sim --test gates g4 -- --nocapture` |
| G4b Not frozen | Over the same 20 runs without commands: at least 5 seeds see hunger deaths, at least 15 see someone leave from hunger or lack of work, at least 15 see someone return, and every seed's harvests differ by at least 20 % between best and worst year. | same run as G4 |
| G5 Speed | 100 years headless in under 60 s, release build. | `cargo run --release -p kepler-cli -- bench --years 100` |
| G6 Causality | Every death by starvation or weakness and every departure, seeds 1..=5 over 50 years, has a chain back to weather or a command. `why` prints it. No event but a root is without cause; causes always precede effects. With `drought 3` and small gifts, every hunger death and hunger departure of those years has the drought in its graph. Causes point the way of their effects: no shortage directly cites what eases it, and no relief, birth, wedding or arrival what makes it less likely, except the trouble it ends. | `cargo test -p kepler-sim --test gates g6` and `cargo test -p kepler-cli g6` |
| G7 Branching | Branch at year 10, `drought 3` in one branch, run both to year 20: population, granary and departures differ; the parent's hash at the branch point and its whole future equal a run that never branched. | `cargo test -p kepler-sim --test gates g7` and `cargo test -p kepler-cli g7` |
| G8 Identity | Someone who left and returned has the same id, name and birth, and a history containing `Left`, `Returned` and everything before. Survives save and load. | `cargo test -p kepler-sim --test gates g8` |

`needs-human`: G5 on the target CPU (Ryzen 5 5600X).

## Milestone 1

| Gate | Passes when | Command |
|---|---|---|
| V1 Builds | Linux: zero clippy warnings. Windows: the workspace builds in CI. | `cargo clippy --workspace --all-targets -- -D warnings`, CI job `windows` |
| V2 Smoke | 600 frames under Xvfb on software Vulkan, exit code 0, no panic. | `xvfb-run -a ./target/debug/kepler-view --speed 25 --frames 600` |
| V3 Pictures | Dawn, noon, night and rain in `docs/screens/`, looked at, nothing broken. | `kepler-view --hour H --shot FILE` |
| V4 Read-only | The viewer cannot reach mutable sim state except by a command. A compile-fail test proves it, another test runs the whole viewer and shows that watching leaves the state hash unchanged. | `cargo test -p kepler-view` |

`needs-human`: H1 (60 fps at 1080p in budget on the RX 6650 XT) and H2 (it feels alive for ten minutes). Commands in `docs/PERFORMANCE.md`.

## Milestone 2

| Gate | Passes when | Command |
|---|---|---|
| L1 Every land lives | G1 to G4b and G6 to G8 pass in all four homelands with the numbers above, read as in the table below. G5 holds for each. | `cargo test -p kepler-sim --test gates`, `kepler-cli bench --land snow` |
| L2 Customs differ | Seeds 1..=10, 100 years, read as in the list below. | `cargo test -p kepler-sim --test customs`, `cargo test -p kepler-sim --lib customs` |
| L3 Four lands, one world | Seeds 1..=10, 50 years, all four homelands joined by roads, read as in the list below. | `cargo test -p kepler-sim --test realm`, `kepler-cli bench --land all` |
| L4 The valley is as it was | Events, people, households, ledgers, months and maps of valley worlds equal digests recorded before homelands existed: seeds 1..=5, and seed 7 with commands, over 50 years. Since customs change, which rightly makes another history, these worlds are founded with `--customs fixed`: the ways of that time. | `cargo test -p kepler-sim --test valley_unchanged` |

What L1 means in each land (written before the lands were balanced):

| | valley | desert | woods | snow |
|---|---|---|---|---|
| Main food (G4b "harvests", G2 sums) | grain | grain from irrigated gardens | game | slaughter from the herds |
| Main threat (G2, G6, G7 "drought") | `drought` | `drought`: the river fails | `cold`: cold wet summers | `cold`: early and long winters |

G2 also sums every other source of food (hunted, gathered, fished, slaughtered, dates, caravans) from events against the ledger.

What L2 asks (written before the customs were built). Every homeland is founded with the same customs, those of today's numbers.
- For each seed no two of the four homelands have the same set of customs in force after 100 years.
- The cause walk from every custom in force ends in weather, a command or the founding in that land. Every change cites something that happened since the custom before it was set, at most 15 years earlier.
- No custom is changed within 5 years of being set, and they hold 10 years or more on average. In each homeland at least two seeds end differently.
- Every form that is reached moves the number it is about by at least 5 % the way it should, against the same world with customs fixed: food in store, people killed by hunger, people to a house, arrivals, hours worked in its season, or the wild stock.
  Corrected after the first measurement: sharing was to be judged by households short. That number has no fixed sign, as the dead are no longer short and a shared shortage touches more homes. Sharing is judged by hunger deaths instead, and has to pass in all four lands.

What L3 asks (written before the road was built). A realm is the four homelands founded from one seed, on one clock, with a road between them.
1. Nothing is lost: at every day end food, money and people of the four lands and the road together equal what the founding put there plus named sources minus named sinks, exactly, in integers.
2. Nothing is on the road longer than its route takes at worst. Every arrival cites the departure in the other land, and no departure is cited by two arrivals. Whatever left has arrived or is still on the road.
3. Not empty: in every seed at least 50 caravans set out in the 50 years and at least one family moved into another land.
4. No land dies out: residents of every land stay within 50..=800 at every month end, as in G4.
5. The road matters: over the ten seeds together fewer people of the four lands die of hunger than in the same worlds with roads closed.
6. Same seed and commands give the same hash at every year end twice, with one thread and with four, and through a save made while something is on the road.
7. L1, L2 and L4 pass unchanged, and with roads closed each land lives exactly as it would alone.

## Command line

    new --seed 7 [--land valley|desert|woods|snow|all] [--roads open|closed] [--customs living|fixed] [--force]   found a world
    run --years 50 [--days N] [--branch NAME|all]
    do drought 3 | do rain 60 | do gift-grain 20 | do cold 3   [--branch NAME]
    status [--branch NAME]
    events [--last 20] [--kind died|left|...] [--person p12] [--branch NAME]
    customs [--branch NAME]                                     every change of a custom
    why <e123 | woods:e123 | death | migration | custom> [--full] [--branch NAME]
    road [--branch NAME]                                        what is under way between the lands
    branch <name> [--from main] [--at-year 10]
    diff <a> <b>
    save <file> | load <file>
    bench [--years 100] [--seed 1] [--land valley|desert|woods|snow|all]

In a world of all lands `--land woods` picks one: `do` needs it, and `status`, `events`, `customs`, `why` and `diff` take it.

All take `--file world.kepler`. Exit code 0 on success, 1 on a reported error.
`why death` and `why migration` explain the latest such event that hunger or lack of work caused, `why custom` all customs in force.
