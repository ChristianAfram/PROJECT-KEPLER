# KEPLER milestone 8, "Ages" (version 2.1): what every agent needs to know

Read `BRIEF_M7.md` first. **Needs merged:** founding, loads and roads between counted settlements (W2, W6), W3 measured. Missing today, built here: the planet has
no ore or salt, and `Counts::of` refuses gods. Numbers are first values to tune, except in gates; costs are estimates until measured.

## 1. One rule, used four times
Customs and works follow it already: *what people lived through in twelve years, each thing once a year, has a weight; when what speaks for a step, less what
speaks against, passes a threshold, they take it, and the event cites those memories.* No dice. We add memories of **others** (a `Dealing`: who, what they did
to us, the event) and use the rule to **invent, kneel or break away, make a law, march**. Only what is **at hand** and what ways can **carry** limits it.

**Crafts** are the eight works and eight new `WorkKind`s, so cost, wear, ruin and upkeep (36 people a work) exist. A row names needs, things at hand and
`Gains`, **never another craft**.

| New craft | Needs that speak for it | At hand | Changes |
|---|---|---|---|
| Kiln | houses burned, store spoiled | clay, wood | fires, spoiling |
| Dung yard | all land sown, poor harvests | herd | harvest |
| Salt pans | store bare, frost | sea or salt lake | spoiling |
| Wells | drought, heat | ground water | drought loss |
| Boatyard | animals scarce, people left hungry | harbour, wood | fish, `planet::Boats` |
| Cart shed | many loads, traders | path, herd | twice the load |
| Walls | raided | stone or wood, 150 people | defence x 2 |
| Tally house | dues in dispute, glut | 300 people or three ways that meet | reach, laws |

The smithy now needs ore and wood, the mill a stream or a herd. Ore and salt also count as at hand if a neighbour who digs them sends loads.
- *Invented* where nobody showed it: the need must weigh three times as much. *Shown* by a year of loads, newcomers or a marriage: the usual weight.
  Founders bring what their mother village uses. *Lost* when none has stood for 30 years; it cites the ruin or the way that failed.
- An **age** is a name given afterwards by a pure function that the sim never calls. Ten, fixed now. Half of all people live with it: clay, iron, wheels, sails,
  walls, letters; lords (under a bond); cities (a third of the food comes by road). War: one settlement in ten marched in ten years. Silence: a fifth
  fewer people than 50 years ago.

## 2. States and war
**Bond.** A settlement has at most one other above it; three or more under one root are a state. Six origins, all dealings: fed us, defended us, lets us have
water, serves our god, is kin (mother village, marriage of heads), beat us. It kneels when they weigh enough, and more than anybody else's.
- *Holds* by the same sum each year. Against: dues taken while we were short, did not come when we were raided, a law against our lessons, a dead head.
- *Costs:* a tenth of harvest and silver goes up by road. One guard for each member and day of travel eats and does not farm. Reach: two days, four with a tally house.
- *Breaks* when the sum is 0 or less and its fighters outnumber the guards who can come; its own members go with it. **Collapse** is this in a chain: dues fail,
  guards go home, nobody comes, the next one leaves. Drought, a faded road, a dead head or one conquest too many can start it.
- *Law:* a root with a tally house makes members keep one of its customs after it had to pay for theirs; it cites that relief.

**War** is a march. *Causes:* they raided us, left us, took our water, kept a full store while we starved, or their god is blamed. It also takes odds of 3 to 2,
from what travellers saw, and food for the way.
- A host is real souls out of their homes, at most one grown person in five, with grain from the store: on the road's books, missing at the harvest.
- Clash: heads x blades x walls x fed, one seeded throw. The fallen are drawn by id and told before the outcome. Booty: 25 kg a head at most, or a bond.
- It turns back with that, when one in ten has fallen, or when food ends. War ends by kneeling, silver, or a year without a march; `Peace` cites which.

## 3. The game
- **The window.** A decision to march, kneel or leave is told 30 days ahead, as a prayer to the god trusted most there. Take its cause away (grain, rain, healing) and it
  is not done, citing the deed. Time slows for prayers from at most five places the player follows.
- **Two powers**, same price for both gods. *Anoint* (300): a head rules in your name. Believers' bonds hold better and every member's shrine pays you, but its dues, wars
  and hunger are credited to you. *Calm* (1 a head, at least 60): a host goes home. Whisper takes all crafts.
- **Choices:** feed the weak or crown the strong; iron for one or for all; save a cruel king who prays to you, or be blamed for his fall. **To lose:** a whole state's
  belief at once, the only place that knew a craft, the world to the rival. Nobody takes orders.

## 4. Data and cost
By settlement: `Crafts` (known as u16; event and idle years of each) 82 bytes; at most 16 `Dealing`s 256; `Bond` and `Rule` (head as soul id, guards, law, arrears) 40;
belief (mean trust and fear of each god, their events, favour) 48. Together under 0.5 KB. Log: at most 4 entries a settlement-year, no payload over 12 bytes.

| New events | Cite |
|---|---|
| `CraftFound`, `CraftShown`, `CraftLost` | memories and thing at hand; load or arrival; ruin or failed way |
| `Knelt`, `BrokeAway`, `StateFell`, `LawMade` | heaviest dealings; the same; its `BrokeAway`s; the relief paid |
| `DuesPaid`, `DuesMissed`, `Anointed` | harvest; shortage; the command |
| `Marched`, `Clashed`, `Fallen`, `Peace` | dealings; march; clash; what ended it |

Things elsewhere are cited by settlement and event; `why` crosses over. **Ledgers:** dues, booty and a host's food are transfers that name both books.
**Cost: at most 0.15 ms CPU a settlement-year.** 0.10: one yearly pass on threads, reading a frozen board of what neighbours can see (32 bytes each). 0.03: carrying out in
id order, serial, so 30 s of W3's ten minutes. 0.02: the log. The daily loop gets nothing new.

## 5. Up close
The yearly pass is one code over a trait of `Counts` and `World`, so an open village decides by the same rule. One sees the new works, dues leaving by cart, guards, the host
going by name and who comes home, an emptied store, graves. **Approximate, and said so:** the clash (no fighting is drawn), belief as one mean in counted places, heads
chosen by age and kin, water rights by cell, ore as yes or no and not as goods.

## 6. Gates (into `docs/GATES.md` before any code)
`ages` = `kepler-cli ages --planets 10 --lucks 4 --years 1000`: 40 worlds, about an hour on 4 idle cores. Tune on planets 11 to 30, judge on 1 to 10.

| Gate | Passes when | Command | Luck or cheating, closed by |
|---|---|---|---|
| A1 No two alike | Each planet's first luck passes 5 ages or more; no two of the 10 in the same order. | `ages --gate a1` | Mere dice: on 8 of 10 planets its four lucks are nearer in order to each other than to other planets. The ten names are fixed. |
| A2 Born of need | Every `CraftFound` cites memories under 12 years old and a thing at hand; in 30 of 40 worlds a craft is lost and found again. | `ages --gate a2` | Citing anything: forget the cited memories, live the year again, and it does not come in 100 of 100. |
| A3 States arise | 30 of 40 worlds have a state of 5 settlements for 50 years; each origin makes 3 to 50 % of bonds. | `ages --gate a3` | One empire everywhere: in at most 4 of 40 one root holds 80 % of people in year 1,000. |
| A4 Falls have causes | Every fall (a root of 5 or more loses half in 20 years) walks back to weather, a command or a founding; 30 of 40 worlds have one. | `ages --gate a4` | Decoration: forget the cited dealings and the bond holds 5 years more in 80 of 100; forget as many others, in at most 30. |
| A5 War adds up | People, food and silver exact at every month end, each fallen soul counted once; war is 1 to 10 % of deaths in 30 of 40 worlds; every war ends in 10 years, with its cause. | `ages --gate a5` | No wars: the 1 %. War that pays: in 70 of 100 both sides together have fewer people a year later than if the march is called off. |
| A6 A choice | 40 runs of 200 years: who anoints ends with more believers than who only helps in 30 to 70 %, and loses half of them by a fall in 10 or more. | `ages --gate a6` | Tuned players: their scripts are frozen with the gate. B5 still holds. |
| A7 True and cheap | 200 villages, a century, full against counted: shares that know each craft, have a bond, lost people to war differ by at most 15 points. Ages cost at most 0.15 ms. W3, E3, E4 and older gates pass. | `ages --gate a7`, `bench --world --years 1000` | 15 points is three standard errors at 200. Cheap because nothing happens: timed on the worlds of A3 to A5. |

## 7. Work
**First, the orchestrator alone:** types and stubs, all events, the hook in `settlements.rs`, save version, gates. Only the orchestrator touches `lib.rs`, `ages.rs`, `settlements.rs`,
`coarse.rs`, `coarse/log.rs`, `events.rs`, `world.rs`, `save.rs`. Worlds of the four lands keep the eight works and their hash,
so `WorkKind::ALL` stays those eight for `valley.rs`, saves and the viewer, and a second list holds all sixteen.

| Package | Owns (in `kepler-sim/src/` unless said), with its own `tests/ages_*.rs` | Gates |
|---|---|---|
| 1 Crafts | `ages/crafts.rs`, `planet/lode.rs`, `works.rs`, `systems/works.rs`, `coarse/{ways,numbers}.rs`, `valley.rs` | A2 |
| 2 Bonds | `ages/{bonds,law}.rs`, `coarse/food.rs`, `systems/{economy,customs}.rs` | A3, A4 |
| 3 War | `ages/war.rs`, `coarse/{folk,homes,look}.rs`, `systems/{migration,demography}.rs` | A5, A7 |
| 4 Gods, telling | `ages/{belief,names}.rs`, `gods.rs`, `commands.rs`, `systems/rival.rs`, `narrate.rs`, `chronicle/ages.rs`, `kepler-cli/src/ages.rs` (all gate runs) | A1, A6 |

**First playable slice:** 60 settlements, 300 years; smithy, walls, tally house; bonds from hunger and defence; one march at a time; the window, *Anoint*, `why` on a broken bond;
a map coloured by root (`kepler-view/src/ui/states.rs`, by whoever is done first). Play it (`needs-human`) before the rest is written.

## 8. Cut, and what would make this stupid
**Cut:** steered battles, troop kinds, sieges, war at sea, captives, treaties, coinage, classes, crafts beyond the sixteen, a diplomacy screen.
**Stupid:** a craft that waits for another; an age that gives a bonus; a fall by a timer or an "instability" number; war that pays, so that every world ends as one empire;
a victory screen; a player who must click 1,000 villages; a prayer every ten seconds; a gate moved because a world was dull.
