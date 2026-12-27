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

## Milestone 3: a game to play (written before it was built)

| Gate | Passes when | Command |
|---|---|---|
| P1 A world is kept | Through the app: found, play, command, save, open again: equal state hash, name and aims. Opening another world leaves nothing of the old one on screen. | `cargo test -p kepler-view --test keeping` |
| P2 Nothing is lost | A save broken off at any point leaves a file that opens. A damaged file is named as damaged, is never overwritten unasked, and its backup opens. Closing the window saves. | same |
| P3 Powers obey the laws | G2, G6 and L3.1 with every command used. Going back to a day gives the hash that day had. V4 still holds. | `cargo test -p kepler-sim`, `cargo test -p kepler-view` |
| P4 Sound follows the world | Every file is listed as CC0 with its source, peaks below full scale, loops without a jump. The mix follows rain, hour, season, land, distance and pause by test. | `cargo test -p kepler-view sound`, `scripts/sounds.py --check` |
| P5 The road is seen | On every day of 5 years: exactly the journeys of the sim that are near a village are drawn there, with the family's true number of people; the map shows every journey. | `cargo test -p kepler-view road` |
| P6 The chronicle is true | Seeds 1 to 10, 50 years, all lands: every entry names events that exist, its numbers equal the log's, the same world gives the same chronicle, and between 1 and 8 entries a land and year on average. Aims are measured from the state alone. | `cargo test -p kepler-sim chronicle` |
| P7 It can be learnt | Every action has a key, is in the help, and can be moved to another key without a clash. All menus work by keyboard alone. No text is cut off at 1280 x 720 and 1920 x 1080. | `cargo test -p kepler-view`, pictures looked at |
| P8 It can be downloaded | The Linux and Windows archives made by CI start from another folder and draw 60 frames there; they carry the licences of everything inside. | workflow `release` |

`needs-human`: how it sounds, how it plays, H1 and H2.

## Command line

    new --seed 7 [--land valley|desert|woods|snow|all] [--roads open|closed] [--customs living|fixed] [--force]   found a world
    run --years 50 [--days N] [--branch NAME|all]
    do drought 3 | do rain 60 | do gift-grain 20 | do cold 3 | do fair 3   [--branch NAME]
    do open-stores 6 | do gift-money 50 | do settlers 4 | do fever 2    [--branch NAME]
    status [--branch NAME]
    events [--last 20] [--kind died|left|...] [--person p12] [--branch NAME]
    do strike home:12|work:0|store | do heal p17 | do inspire p17 mill   aimed at one thing
    customs [--branch NAME]                                     every change of a custom
    works [--branch NAME]                                       what was built, whose idea it was, and what became of it
    why <e123 | woods:e123 | death | migration | custom> [--full] [--branch NAME]
    road [--branch NAME]                                        what is under way between the lands
    branch <name> [--from main] [--at-year 10]
    diff <a> <b>
    save <file> | load <file>
    bench [--years 100] [--seed 1] [--land valley|desert|woods|snow|all]

In a world of all lands `--land woods` picks one: `do` needs it, and `status`, `events`, `customs`, `works`, `why` and `diff` take it.

All take `--file world.kepler`. Exit code 0 on success, 1 on a reported error.
`why death` and `why migration` explain the latest such event that hunger or lack of work caused, `why custom` all customs in force.

## Milestone 4

Written before the works were built. "Grown" means a world with living customs and works, as the game founds it.

| Gate | Passes when | Command |
|---|---|---|
| W1 It grows | Every land, seeds 1..=10, 100 years, no commands: the mean number of residents in years 91 to 100 is at least 1.6 times that of years 1 to 10 in 8 of 10 seeds, and stays within 50..=800 in all. | `cargo test -p kepler-sim --test works w1` |
| W2 Not a ladder | Over those 40 runs: hunger still kills in at least 20, a work falls to ruin in at least 12 and one that was worn is mended in at least 12. | same run |
| W3 Causes | Every `IdeaCame` cites what somebody lived through or a command; walking back from every work ends in weather, a command or the founding. Every finished work cites its beginning, every ruin what ruined it. | `cargo test -p kepler-sim --test works w3` |
| W4 Worth it | Each kind of work moves the number it is for by at least 5 % the way it should, against the same world without it. | `cargo test -p kepler-sim works` |
| W5 Histories differ | The order in which works were finished differs between any two lands of a seed, and takes at least 5 forms over 10 seeds in each land. | `cargo test -p kepler-sim --test works w5` |
| W6 The old gates hold | G1 to G8, L1 to L4 pass, with works in every world that has living customs. | `cargo test -p kepler-sim -p kepler-cli` |
| F1 Fire | A struck house burns, its people live and are housed, and it stands again after work was done on it. A fire takes food only through `Food::Burnt`. Storms set fires without the player, and rarely. | `cargo test -p kepler-sim --test fire` |
| F2 Pointed powers | Each acts on what it is aimed at and on nothing else; aimed at nothing it is logged and does nothing. A whispered idea makes its work the next one begun in at least 8 of 10 seeds, and a village too poor for it does not begin. | `cargo test -p kepler-sim --test powers` |
| S1 Seen | Every kind of work in every land is drawn being built, standing and ruined, on its site, and nothing grows through it. | `cargo test -p kepler-view`, pictures looked at |
| S2 Told | A work's page says what it is for, whose idea it was, why, and how far it is. Clicking it opens the page. The powers can be used from the page of a person, house or work. | `cargo test -p kepler-view` |
| S3 Alive | Sheep, cattle, goats, reindeer, hens, dogs and birds where the land has them, at no more than 1 ms a frame of processor time for 200 of them. | `cargo test -p kepler-view`, pictures looked at |

## Milestone 5: faith (written before it was built)

"Kind", "cruel" and "absent" are three scripted players: the first helps in need, the second strikes, the third does nothing.

| Gate | Passes when | Command |
|---|---|---|
| B1 Power is earned | Favour is a ledger: at every day end it equals what logged acts brought minus what powers cost, exactly. A power without favour is refused and logged. | `cargo test -p kepler-sim --test faith b1` |
| B2 Belief has causes | Every change of trust or fear cites something the person lived through or was told. Over 40 runs at least 20 % of what people credit to a god is right and at least 20 % is wrong, and each is marked as such. | same, `b2` |
| B3 Choices show | Every land, seeds 1..=10, 50 years: kind leaves more trust than fear, cruel more fear than trust, in 8 of 10 seeds; what stands and which customs hold differ between the two in 8 of 10. | same, `b3` |
| B4 It can be lost | Absent has no believer left within 60 years in 8 of 10 seeds; kind still has some after 100 years in 8 of 10. | same, `b4` |
| B5 The rival is fair | It uses the same commands at the same prices and knows nothing that a player cannot see. Against kind it ends with more believers in 30 to 70 % of 40 runs. | same, `b5` |
| B6 Seen and told | Prayer, shrines and feasts are drawn where the sim has them. A person's page says what they believe and which event made them. | `cargo test -p kepler-view`, pictures looked at |
| B7 The old gates hold | G, L, P, W and F gates pass, and a world founded without gods has the hash it had in 1.1. | `cargo test --workspace` |

`needs-human` H3: twenty minutes of play. Would you start a second world?

## The planet engine (a test, on its own branch)

| Gate | Passes when | Command |
|---|---|---|
| E1 Fast | 1,000 settlements, 1,000 years: at most 10 minutes on 4 cores and 2 GB. | `kepler-cli bench --settlements 1000 --years 1000` |
| E2 True enough | Every land, seeds 1..=10, 100 years, coarse against full: mean residents, births and hunger deaths within 10 %, their spread over the seeds within 25 %. | `kepler-cli bench --compare 10 --years 100` (fails today, see B4) |
| E2b True over many lives | Added 25 December 2026 beside E2, same limits: 200 seeds a land instead of 10. The full model against itself with other luck misses E2 in 42 of 42 pairs, so ten seeds measure luck. E2 stays as it is and stays reported. | `kepler-cli bench --compare 200 --years 100` |
| E3 Nobody lost or invented | 100 times: full, a month, coarse, a year, full again. People, food and money add up exactly; whoever was seen has the same name, parents and past. | `cargo test -p kepler-sim --test coarse e3` |
| E4 Looking is logged | Same seed and commands, with looking among them, give the same hash twice and with one thread or four. | same, `e4` |

## Milestone 6: blood (written before it was built)

| Gate | Passes when | Command |
|---|---|---|
| T1 Ties have causes | Every tie (friendship, love, grudge, feud) cites what the two lived through; walking back ends in weather, a command or the founding. No tie to somebody who never shared the village. | `cargo test -p kepler-sim --test ties t1` |
| T2 They matter | Against the same world in which everybody has just met (month by month), over 40 runs: who marries, who shares food and whose idea is followed each differ in at least 20 % of cases, the way the tie should move them. | same, `t2` |
| T3 They are inherited | In at least 20 of 40 runs of 100 years a feud outlives both people who began it, and at least half of all feuds end, each with its cause. | same, `t3` |
| T4 Stories | Every land and seed gives at least 10 stories in 100 years: 4 or more linked events about the same people or houses, over at least 2 years, each with a turn. No two of a world are of the same events. | same, `t4` |
| T5 The old gates hold | All earlier gates pass; 100 years take at most 1.3 times as long as before. | `cargo test --workspace`, and the same with `KEPLER_GODS=on KEPLER_TIES=on`; runs that order powers keep ties but no gods there, since powers cost favour |
| T6 Only adults court | Four lands, seeds 1 to 10, 100 years, every month end: no courting, love, wish or marriage with somebody under 18 or over 45, married elsewhere or close kin. | `cargo test -p kepler-sim --test ties` |

## Milestone 7: world (written before it was built)

| Gate | Passes when | Command |
|---|---|---|
| W1 A land that makes sense | 20 seeds, each at most 10 s: 25 to 45 % land; every river runs downhill to a sea or lake; it is wet where wind meets mountains and dry behind them, warm at the equator, cold at the poles and on heights; every people finds at least 100 good sites. Same seed, same planet. | `cargo test -p kepler-sim --test planet w1` |
| W2 Villages found villages | 10 seeds, 1,000 years from the first villages: at least 300 settlements in 8 of 10. Each has a founding event with its cause, and its founders, food and money leave the books of the mother village. | same, `w2` |
| W3 Fast enough with everything on | 1,000 settlements, 1,000 years with founding, trade and roads: at most 10 minutes on 4 cores and 2 GB. | `kepler-cli bench --world --years 1000` |
| W4 Any village can be entered | Any settlement opens in full in at most 2 s, and closes again; gates E3 and E4 hold in the whole world. | `cargo test -p kepler-sim --test planet w4` |
| W5 Towns grow for a reason | Year 1,000, 8 of 10 seeds: the largest settlement has 10 times the people of the middle one, and the largest tenth is well placed (a great river, a harbour, or three ways that meet) twice as often as all of them. Fixed on 25 December 2026, before any town had grown: a great river carries at least 500 m³/s, a harbour is on the sea, and the ways that meet are roads, the highest grade. | same, `w5` |
| W6 Roads carry life | 10 seeds: in years of hunger, villages with a road to a full neighbour lose fewer people than those without; every load is on both books. | same, `w6` |
| W7 Shown | From the world to a street without a loading screen, every settlement on the map, each with its page. The look and 60 fps are `needs-human`. | `cargo test -p kepler-view world` |

## Milestone 8: ages (version 2.1)
Written on 26 December 2026, before any code. `ages` = `kepler-cli ages --planets 10 --lucks 4 --years 1000`: 40 worlds. Tuned on
planets 11 to 30, judged on 1 to 10. Terms are those of `docs/briefs/BRIEF_M8.md`.

| Gate | Passes when | Command | Luck or cheating, closed by |
|---|---|---|---|
| A1 No two alike | Each planet's first luck passes 5 ages or more; no two of the 10 in the same order. | `ages --gate a1` | Mere dice: on 8 of 10 planets its four lucks are nearer in order to each other than to other planets. The ten names are fixed. |
| A2 Born of need | Every `CraftFound` cites memories under 12 years old and a thing at hand; in 30 of 40 worlds a craft is lost and found again. | `ages --gate a2` | Citing anything: forget the cited memories, live the year again, and it does not come in 100 of 100. |
| A3 States arise | 30 of 40 worlds have a state of 5 settlements for 50 years; each origin makes 3 to 50 % of bonds. | `ages --gate a3` | One empire everywhere: in at most 4 of 40 one root holds 80 % of people in year 1,000. |
| A4 Falls have causes | Every fall (a root of 5 or more loses half in 20 years) walks back to weather, a command or a founding; 30 of 40 worlds have one. | `ages --gate a4` | Decoration: forget the cited dealings and the bond holds 5 years more in 80 of 100; forget as many others, in at most 30. |
| A5 War adds up | People, food and silver exact at every month end, each fallen soul counted once; war is 1 to 10 % of deaths in 30 of 40 worlds; every war ends in 10 years, with its cause. | `ages --gate a5` | No wars: the 1 %. War that pays: in 70 of 100 both sides together have fewer people a year later than if the march is called off. |
| A6 A choice | 40 runs of 200 years: who anoints ends with more believers than who only helps in 30 to 70 %, and loses half of them by a fall in 10 or more. | `ages --gate a6` | Tuned players: their scripts are frozen with the gate. B5 still holds. |
| A7 True and cheap | 200 villages, a century, full against counted: shares that know each craft, have a bond, lost people to war differ by at most 15 points. Ages cost at most 0.15 ms. W3, E3, E4 and older gates pass. | `ages --gate a7`, `bench --world --years 1000` | 15 points is three standard errors at 200. Cheap because nothing happens: timed on the worlds of A3 to A5. |

## Milestone 8b: cities (version 2.1b, ADR 0007)
Written on 26 December 2026, before any code. Terms: `docs/briefs/BRIEF_CITIES.md`. Worlds of 10,000 sites; seeds 1 to 10 are for tuning, **11 to 20 are judged**, once per version. All numbers were proposed before anything was measured. Older gates stay as they are, G4 and W1 (works) for the lone valley.
**Town** here: 2,000 heads, under half of hands in the fields, a third of the food from other settlements, all three for ten years running. A big farming village is none.

**C1 failed on 26 December 2026** for quarters of three or six averaged bands, in the experiment made before building: hunger deaths fell by
57 to 100 %. C1 and C2 stay here as failed for that design.

Weighted homes instead: in a town at most K homes are kept, each standing for w. Limits as in C1, fixed after a first look at 20 to 30 seeds and
before the 150 that judge them.

| Gate | Passes when | Command |
|---|---|---|
| C1w Weights are true | Settlements of 8 and of 32 villages' homes, K = 400 against weight 1, 150 seeds a land: residents, births, hunger deaths: every mean within 10 %, every spread within 25 %. After 1,000 years residents within 10 %. | `kepler-cli bench` (weights) |
| C2w Cheap at every size | 10 million people cost at most 30 times a village of today in the same run, and 1 MB; ten times the people at most 1.2 times the time. | same |

First judgement, 26 December (3f4f207, seeds 1 to 150): **both failed**. C1w 23 of 24 lines, valley hunger deaths at 32 villages +14.4 %
(limit 10); C2w ten times the people up to 1.29 times the time. Judged anew on seeds 151 to 300 once rules that ask "did anybody" are asked by
ward, with a line more: hunger deaths of the last century after 1,000 years within 15 %, 150 seeds a land (40 until 27 December: two equal models would then miss it in up to 46 % of runs; changed before any judgement).
27 December, seeds 1 to 150 (0f8ef4a): **C2w met** (16.1 villages, 0.93 to 1.04 times, 0.67 MB); **C1w not met**, 34 of 40 lines, see `BLOCKERS.md` B8. Seeds 151 to 300 unused.

| Gate | Passes when | Command | Cheat or luck, closed by |
|---|---|---|---|
| C1 Quarters are true | 200 seeds a land, 100 years, against the stored lives of the **full** model: residents, births, hunger deaths: every mean within 10 %, every spread within 25 % (12 lines). After 1,000 years against `Counts`: residents within 10 %. | `kepler-cli bench --compare 200 --level quarters --years 100`; `--compare 50 --against counts --years 1000` | Tuning to the mean: the spread counts too. A stale table: it carries the hash of the model that made it, and ten seeds of it are run anew each time. |
| C2 Cheap at every size | A quarter costs at most 0.02 ms a year, a village all in 0.05 ms, a city of 10 million 3 ms. Ten times the people in as many quarters: at most 1.2 times the time. At most 0.5 log entries a settlement and year are left in memory after a century. | `kepler-cli bench --cities` | Cheap because nothing happens: timed on the worlds of C5 and C6 while they run, with trade, moves, fever and log on; the city of 10 million has births and deaths within 10 % of its table. |
| C3 Nobody lost, nobody changed | 100 rounds each at 300, 3,000, 30,000 and 10 million people: look at a ward, a month, look away, 1 to 120 years, look again, save and load in between; in half of them the place gains or loses a quarter meanwhile. Heads by sex and birth year, food and silver exact each month over all books. All who were seen have the same id, name, parents and past, or their logged death, **also those who moved elsewhere**. Same hash on one thread and four. | `cargo test -p kepler-sim --release --test who c3` | Seen people who conveniently die or leave: their yearly risk of both is within 15 % of the unseen of their age. |
| C4 Growth has causes | Of the ten worlds at least 8 have a city (20,000) by year 1,500. The same worlds with moving switched off, with loads switched off, and with craft unpaid: at most 1 of 10 each. In 20 worlds whose first town loses all its ways ten years earlier, it is a town a century later in at most 5; uncut in at least 15. Every comer's entry cites work, price, kin or danger at one of the two ends, and the leaving entry in the other book. | `kepler-cli cities --gate c4` | Citing without effect: hence the worlds without the cause. Judged by cities, not towns: in the toy 6 of 8 worlds without moving still had a place of 2,000 by then. One reason for all: none is cited in more than 70 %. |
| C5 A ladder, not a lift | At years 1,000 and 2,000, in 8 of 10: largest at least 10 times the middle one **and a town**; the middle one at most 600; at most 10 % of settlements are towns; the size of the tenth largest at most a third of the largest. | `kepler-cli cities --gate c5` | A big farming village (12 to 14 times the middle in the toy without moving): hence "and a town". One lucky giant: also with the largest left out, the next is at least 5 times the middle. Place decides nothing: W5's well placed sites hold twice their share of the largest tenth. Place decides all: with other luck the same site is the largest in at most 8 of 10 reruns. |
| C6 Possible, not certain | 10 planets, 6,000 years: a megacity on at least 2 and at most 8. On the same planets without coal, ore and rivers over 100 m3/s: none. Each stands on at least 5 of the ten crafts, whose needs are in its chain of causes. | `kepler-cli cities --gate c6` (about 2 hours on 4 cores [est]) | By date: the first ones lie 500 years apart or more, earliest to latest. By size alone: taking the way or the craft that feeds it takes half its people within 50 years. |
| C7 Falls for a reason | Of all cities in the worlds of C6 that lost half their people within 100 years, each has a chain to a cut way, fire, fever, raid, lost dues or drought; at least four kinds occur, none makes up more than half. Twins, 20 seeds: all ways cut: food price doubled within a year and 30 % gone in ten; uncut: at most 10 % gone. At least 20 % of ruins are settled again. | `cargo test -p kepler-sim --release --test falls c7` | Naming whatever happened lately: undoing the cited cause on the day it began saves the city in at least 12 of 20 falls; undoing one uncited trouble of the same years in at most 5. |
| C8 Drawn is counted | 50 settlements from 100 to 10 million people, every 25 years of their lives: houses, empty houses and lights drawn for each quarter equal the counts; no standing house moves or turns when others are built; every street lies on an arm or leads to one; at most 100,000 houses in any picture; `Growth` at most 2.6 KB. | `cargo test -p kepler-view --release city` | A pretty picture of nothing: two cities with other histories differ in more than half their house places; one world drawn twice is equal. 60 fps, under 4 GB: `needs-human` (H5). |
| C9 The first town comes in time | From the button to the waking god at most 60 s on 4 idle cores. Nothing is a town then, and the largest place has at most 1,500 people. At 5 years a second the first town stands within 5 real minutes in 8 of 10 worlds, and the clock slows for it. | `cargo test -p kepler-view --release first_town` | Starting with the town made: hence the state at waking. A speed only on the label: years counted against the clock on 4 cores with 450 settlements. |

**If a gate fails after the ladder of `docs/SWARM.md`:** C1: six bands, then nothing unwatched switches and C2 is reported red. C2: fewer settlements, never smaller cities (ADR 0007). C5: rule 1's rate is the only number that may be tuned. C6: a planet without a megacity is a result; the limits stay and it is reported.
**Weak spots, known:** C4, C5 and C9 rest on a toy model with 400 sites (first town 485 to 1,435 or never, by the rate of leaving; cities that shrink again if villages may clear 1,000 ha); C6's 2 to 8 is a wish, not an estimate.

## Milestone 9: myth (2.3), flesh and stars (3.0)
Written on 26 December 2026, before any code; none of these limits has been tried yet. World: 40 villages, seeds 1..=10, 600 years, the
players of milestone 5. `cargo test -p kepler-sim --release --test myth y1` and `--test life s1`, unless said. Terms: `docs/briefs/BRIEF_M9.md`.

| Gate | Passes when | Luck or cheating, closed by |
|---|---|---|
| Y1 Rooted | At every year end every held telling walks back to a logged event or is marked made up, and facts plus changes give the telling held; also after save, look and look away. | Marking all, or hanging all on one event: made up at most 30 %, founding 10 %, any kind of root 40 %; slots match the root at birth. |
| Y2 Drift by rule | Of one root in two villages after 300 years, 2 to 4 of 6 slots differ on average; each change was possible that day. | Noise: held against another village's state, at most 60 % of Doer and Lesson changes would have been. |
| Y3 Teachings rule | The taught form is kept 1.5 times as often as in the same worlds without myths; splits in 5 of 10 seeds; B1 to B5 hold; 0.05 ms, 8 bytes (`kepler-cli bench --settlements 1000 --years 1000 --myths on`). | Teaching what is done anyway: only forms not in force when taught count. |
| Y4 Misread | 50 finds or more, 20 to 80 % read wrongly and marked, no reading over 50 %; the page equals the log (`cargo test -p kepler-view told`). | Dice: the same ruin before a people of fever and one of hunger is read as each knows it, 20 of 20. |
| S1 Lawful | 10 scripted lives: same hash twice, on one and four threads, through a save in mid-life; ledgers exact. | Idle choices: each of the 8 changes the state. A life without choices equals the watched village in people, books and months. |
| S2 500 years on | In 8 of 10 seeds a lasting thing (a place lived in, a form kept, a work shunned, whose god is held to) has a chain of at most 40 causes to a `Choose`; in reruns with other luck from the next day it is there in 7 of 10 with that choice, in at most 3 of 10 without. About 20 minutes on 4 cores. | Everything changes everything: hence the reruns without it. Picking afterwards: it is named from the first run; coin flips pass a seed in 3 %. Things that name the life itself do not count. |
| S3 A game | Peacemaker, climber, wanderer, 20 lives each: none is best in children, silver and tellers at once; 20 to 60 % of requests refused; every death goes to a living heir by rule or ends the line; 8 of 20 lines reach a third life. | Refusal by dice: friends agree twice as often as strangers. |
| S4 Told truly | Histories equal every month to the split, each difference in one log only; same world, same film; captions equal the log, village shots have their replay's hash (`cargo test -p kepler-view histories`, `film`). | Empty lists: 12 shots of 5 kinds; drought against none gives 10 differences. |
| S5 An earned end | 20 seeds, no player, 6,000 years: 4 to 16 ships, each with 5 crafts and their needs in its chain, crew, food and metal exact; an end only with nobody alive. | A ship by date: without one of its crafts none leaves, 20 of 20; first ships lie 500 years apart or more, earliest to latest. |
