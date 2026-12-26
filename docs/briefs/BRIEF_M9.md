# KEPLER milestone 9, "Myth" (2.3) and "Flesh and stars" (3.0): what every agent needs to know

Read `BRIEF_M5.md`, `BRIEF_M7.md` and `BRIEF_M8.md` first. Nothing here is built or measured. Myths are chosen at the founding (`WithMyths`); without them a world keeps its hash.

## 1. Myth
**A telling is six slots, never free text**; `narrate` makes the sentences. At birth they hold what people saw, so Doer is whom `Credited` names and may be wrong from the first day.

| Slot | Can change when | Becomes |
|---|---|---|
| Doer (you, rival, nobody) | the village now holds most to another god | that god |
| Hero (person, house) | nobody alive knew them and a greater name is known here | that name, always of somebody real |
| Number (one, few, many, most, all) | the teller was not there | one step up, never down |
| When | the last resident born before it dies | "our grandparents' time", then "long ago" |
| Where | told in a village with such a place (river, ruin, shrine) | there |
| Lesson (keep a `Form`, shun a `WorkKind`, none) | the last 12 years speak more for another | that one |

- **Birth:** what a tenth of the village lived through, a founding, a fall, a work's first or last day; one a year at most. Never call `stories()` in a step: it walks the whole log.
- **Change:** the state says what is possible, dice only whether it happens: one slot, once in 10 years at most. It makes a new `Tale` whose event cites the telling before and what made it possible.
- **Travel** with founders, families, loads and weddings. A village holds 8 stories; the least known is forgotten. Two of a kind may merge and keep both parents.
- **Teaching:** known to 60 % and told at a standing shrine. It changes a tenth as often, not at all where a tally house stands. It counts in `customs` like `Dreaded` (weight 3);
  a shunned work is not begun. L2 lets a custom cite 15 years back at most, so a teaching is renewed by an event every 12 years, and that is cited.
- **Split:** a teaching that descends from another and differs in Doer or Lesson. A religion is the villages whose teachings share an ancestor. If two hold 30 % each in one village, the smaller camp may leave and found its own.
- **Belief:** a story with a god in it renews trust or fear once a year, by less than a year's fading. It slows forgetting and never stops it, or B4 falls.
- **Ruins:** who clears or settles a place finds a store, graves, a shrine, burnt walls, but no history, and reads it by the story they hold or the trouble they know that fits: graves are fever to one people, hunger to another. `right` compares that with the logged end.
- **Every story shows its root:** *lived* (an event), *found* (a ruin whose end is logged) or *made up* (no event; when, where and to explain which old custom or find).
- **The player's verb: `Dream { person, tale, slot }`**, 60 favour: put a slot right, or your name on the rival's deed. The village follows if it listens to that person (`ties::spokesman`). The rival can do it too.

## 2. One life
- **Commands** `Live { person }`, `Choose { choice }`, `LeaveLife`. A choice is kept as that person's will; systems ask `life::will_of` where they ask `ties` today (`suitor`, `spokesman`, `goer`, `follows`, sharing food) and in `choose_trade`. Without an answer in time nature decides. The sim never waits.
- **Eight choices:** trade; court or refuse; give or deny food; quarrel or forgive; speak for a work or custom; tell a story truly or with a slot changed; pray or turn away; stay, go or lead founders out.
- **Why it is a game.** *Hours:* the world stops one evening a season, 18 to 21 o'clock at walking pace. Acts cost half an hour or more, and choices come from whom you stand beside, not from a list. *You know what they know:* no log, favour, `right` or facts until death; a god hears what is told of him and cannot check it. *Others refuse*, by their ties. *It costs the god:* prayers go unheard, the rival goes on, and using a power ends the life for good.
- Seasons between pass in seconds; aim at 75 minutes a life. Walking is the viewer's, the sim knows place and hour (`approximate`).
- **Death:** the heir is the grown child closest by ties, else spouse, else nearest kin, else who was told most. If all are under 14, nature lives the years until then. Nobody left: the line ends. Or be a god again. Then "What became of it" with its chains, and "live it otherwise": a branch at the day of a choice.

## 3. Histories, film, end
- **Side by side:** two branches of one archive, one map with a divider, one clock and camera, and what is only here or there, the first difference first, each with `why`. Villages pair by id before the split, by site after it. Close up a key swaps the worlds; never two 3D villages at once. The second world is an `Outline`, 16 bytes a village every 25 years (64 MB for 10,000 of each), and loaded where one looks.
- **Film:** `film(&world) -> Vec<Shot>`, pure: 12 shots, 90 seconds, at most 4 of a kind. Map shots come from the `Outline`; up to 6 village shots are lived again from a snapshot on a copy, and people drawn from counts are captioned so. It plays in the game; `--film DIR` writes numbered PNGs. No encoder.
- **End:** nobody alive; or you are forgotten (as now); or the first ship: a state's work that needs late crafts, goods from three places by road, years of labour and a reason (a dying land, or a teaching). Crew, food and metal leave the books as founders do. Last page: the story of you that they take along, beside what happened.

## 4. Data and cost
`TaleId { home, nth }`, given out per village, so threads need no lock. `Tale { event, from: [TaleId; 2], telling }`: 40 bytes. `Tales { made, held, taught }`: 256 bytes a village besides `made`. `Facts`: 16 bytes a root.
`Tales` is one field of `World` and of `Counts`, like `Customs`. Full: a byte a person says which of the 8 they know. Counted: shares only.
- **Limit 0.05 ms and 8 bytes a village and year** (an entry in ten years); aim at 0.01, as ADR 0006 leaves 0.1 ms for everything in 2.2. Yearly, over `held` only.
- Once a century, versions that nobody holds, cites or descends from are dropped and counted. Roots and their first chain of causes are pinned.
- **Two traps in today's code:** `Counts::of` refuses a world with gods; and `look` renumbers all counted events, so every id in `Tales` must go through its table or chains break unseen.

| New event | Cites |
|---|---|
| `TaleBorn`; `TaleMadeUp` | the event and its `Credited`; the custom or find it explains |
| `TaleHeard`; `TaleChanged`, `TalesMerged` | the arrival and its telling elsewhere; the telling(s) before and what made it possible |
| `TaleTaught`, `TeachingRenewed`, `TeachingSplit` | the telling, the shrine or feast, the older teaching |
| `TaleForgotten`; `RuinFound { find, read_as, right }` | the death or the story in its place; the ruin's end and what the reading came from |
| `LifeTaken`, `LifeLeft`; `LifeHandedOn`, `LineEnded` | the command; the `Died` and the tie that chose |
| `Chosen`; `KeptCompany` (once a month and pair) | the command, then what raised the question; the `Chosen` evening |
| `ShipBegun`, `ShipLeft`, `WorldEnded` | reason and crafts; the work; the last death |

**From 2.0:** causes and `why` across villages; dead villages keep site, record and end; a snapshot on disk every 250 years; thinning respects pins.
**From 2.1:** states with a store and a logged fall; `TeachingSplit` as a dealing; crafts late enough for a ship to the stars. `BRIEF_M8.md` ends at iron and letters: without more of them **the ship is cut**.

## 5. Shown, four screens at most
(1) *Told and happened:* the telling left, the facts right, the changes between with year, village and reason, the root on top; opened from shrines, ruins, people and chronicle. (2) *A life:* a strip with hours and what the person knows; at death "What became of it". (3) *Two histories.* (4) *Film*, also the end. The map colours villages by teaching; tellers sit at fire and shrine.

## 6. Gates (into `docs/GATES.md` before any code)
World: 40 villages, seeds 1..=10, 600 years, the players of milestone 5. `cargo test -p kepler-sim --release --test myth y1` and `--test life s1`, unless said.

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

`needs-human` H4: live one life to its end. Did you want to know what became of it?

## 7. Work
First the orchestrator, one commit on `m6/both`: events, commands, save version, stubs. Only the orchestrator touches `events, commands, save, world, narrate, lib, systems/mod`.

| Package | NOW, on today's code | After 2.0 (ship and splits after 2.1) |
|---|---|---|
| R1 Tales | `tales.rs`, `systems/tales.rs`, `tests/myth.rs`: Y1, Y2 in the four lands and over their road, old ruined works as finds | dead villages, splits, Y3, Y4 |
| R2 Far belief | `coarse/belief.rs`: trust, fear, favour, shrines in `Counts`, through `look` and back. 2.1 needs the same 48 bytes: build it **once**, here | `coarse/tales.rs`, dropping, speed |
| R3 One life | `life.rs`, `tests/life.rs`, one question each in `ties, demography, migration, customs`: S1, S3 in one village. Merge before 2.1 starts, which owns three of these files | founders, S2; `ship.rs`, S5 |
| R4 Shown | `film.rs`, `outline.rs` in the sim; `film.rs`, `ui/histories.rs` in the viewer: S4 | `ui/told.rs`, `living.rs`, end |

If time runs out: R1, R2, told and happened, R3, histories, film, ship, in that order. Try S2 with R1 and R3 before the viewer of a life is built: if it fails, 3.0 has no point.

## 8. Cut, and what would make this stupid
**Cut:** free text, new gods and rites, languages, stories of each person's own, new kinds of custom, children as players, interiors, fighting by hand, video files, landing elsewhere.
**Stupid:** random change called myth; a page to read instead of a glance; every story about hunger; a life that waits for its next question; a living player who sees the log; "because of you" for what would have come anyway; a film of slow flights over roofs; a ship for waiting.
