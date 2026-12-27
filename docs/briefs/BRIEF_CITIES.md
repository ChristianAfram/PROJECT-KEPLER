# KEPLER 2.1b "Cities": from village to megacity, and back

Extends `BRIEF_M8.md`; ADR 0007 binds. Nothing here is built. **[code]** read in `m7/found`, **[log]** measured by earlier runs, **[toy]** my Python toy (`scratchpad/cities/toy4.py`, not the simulation), **[est]** reckoned, **[hist]** real history from memory.

**Section 2 (averaged quarters) failed its experiment on 26 December 2026** (hunger vanishes). Weighted homes take its place if they pass: a home stands for w homes, nothing is averaged. Rules of growth, falls, drawing and gates C3 to C9 stand. **Rules 1 and 2 alone made no town** in the simulation (row 105 of `PROGRESS.md`): rule 3 now has goods of three ranks, which need about 100, 2,000 and 20,000 customers in reach.

## 1. What stops growth today, in the order it binds
| Limit | Where | People |
|---|---|---|
| 1. Own fields: 150 to 190 ha in the valley, fixed; works add at most 54 % land and 6 % corn | `homeland.rs`, `works.rs` [code] | 190 bare, 400 with works (desert 190/400, woods 300/430, snow 250/370) [est] |
| 2. Founding: from 200 people on (150 must stay) up to a third leaves | `found.rs` [code] | cuts back at 200 to 500 |
| 3. Coming: only if the store is `Ample` or land lies idle, one household a month; whoever leaves is "gone beyond" | `folk.rs`, `continent.rs` [code] | who lives by bought food draws nobody, ever |
| 4. Plots: `HOMES = 120`, about 5 a house, at most 8 | `valley.rs` [code] | 600, hard stop 960. Largest ever seen 641 [log] |
| 5. Carrying: 60 days a seller and month, 500 kg a load, 5 days' reach | `continent/trade.rs` [code] | about 11,000 at the best place if each of 100 neighbours spares 30 t; 23,000 if all carriers did nothing else [est] |
| 6. Head counts in `u16`, moves in `i16` | `coarse/log.rs`, `coarse.rs` [code] | 32,767 |
| Drinking water, firewood | not in any book | never. Left so: disease does that work below |

So food could feed 11,000 where houses stop at 600. Largest to middle is 1.5, W5 asks 10 [log].
**Wider land is not the cure.** With room for more fields alone the toy makes farming villages of 3,000 everywhere, no city in 2,000 years, and the same places with trade or moving switched off: everybody breeds up to the land and eats the surplus.

## 2. One level for everybody nobody looks at
A counted village with gods costs 2.27 ms a year, a megacity soul by soul 56 s a year and 700 MB [est]. ADR 0006 leaves 0.1 ms for everything (860 times under 86 ms): 23 times less than now.
**Three levels.** *Full*: one ward. *Souls*: today's `Counts`, only where somebody known still lives. *Quarters*: all others, villages too. A village is one quarter, a city up to 64. **So there is no size at which a settlement changes models:** it only gets a second quarter. Size decides nothing, looking does.

| Data | Holds | Bytes |
|---|---|---|
| `Quarter` | heads by sex and year of birth (200 `u32`), three bands of house (poor, middling, rich: heads, purse, pantry, hunger, health), hands by trade, married by age, houses, empty, hectares, founded | 1,000 |
| `Quarters` | 1 to 64 of them; fields, stocks, market, works, customs, belief as in `Counts`; first number of each birth year; kin elsewhere (8 places); up to 24 neighbours | +1,200 |
| `Kept` | a known person outside a watched ward: the `Soul` of today and where | 48 |

10,000 villages 22 MB, a megacity 65 KB [est].
**A year of a quarter:** 12 steps of food (field, price, ration, three bands eat, hunger kills by band), then one step for births, deaths, weddings, trades, belief. Weather is drawn once a day for each of the 96 weather regions, not for each village. Heads are drawn, not rounded (binomial below 1,000, normal above), or small villages would lose their luck.
**Hunger** goes by band, the poorest first, with the ration and the custom `Sharing` of today. **Fever** by quarter: comes with a load or a comer (cited), spreads by people per hectare. **Marriage** by age and band. **Belief and customs** by quarter: shares and the twelve-year memory; the settlement's custom is that of most heads. **Causes** stay as they are: the counted log names nobody already, so every `Told` keeps its citations.
**Cost, limits:** 0.02 ms a quarter and year inside (0.01 to 0.015 [est]); between settlements 0.03 ms. Today loads cost 0.12 and founding with weddings 0.30 ms a village and year [log], twenty times the new inside: so loads go **twice a year** (after harvest, in spring), places are sought only in the year somebody leaves, weddings between villages exchange heads. All in 0.05 ms: 10,000 villages x 10,000 years = 21 minutes on 4 cores against 16 hours. A megacity: 64 quarters 1.3 ms and its market, at most 3 ms: a village and a third of today.
**The log is the harder limit.** 26 entries of 75 bytes a village and year [log] would be 197 GB. One `YearCounted` entry (64 bytes) replaces the yearly ones, only turns of fate get their own, thinning leaves 0.5 a year in memory (4 GB); the rest goes to disk with the snapshots.
**Held against the truth** as E2b does: 200 seeds a land, 100 years, the same limits, but against the *full* model, whose 800 lives are run once and kept as a table (3 hours [log]); not against `Counts`, or two errors add up. And 1,000 years against `Counts`, for drift.

### Who somebody is
- **A number for all.** Births and arrivals go on being numbered in order (ADR 0006). `u32` with one bit used lasts a city of 10 million 6,000 years. No name, no memory until drawn.
- **A ward is 120 houses, about 600 people,** because the full model and the viewer hold exactly that. Looking draws a ward out of its quarter's table (by seed, settlement, ward and day of the first look): its heads, food and silver leave the quarter's books and enter the ward's. A village is one ward, so all of it.
- **Looking away** makes the ward `Counts`, as today, at 3.4 ms a year, until the last person seen has died (at most about 90 years, 0.3 s in all). Then it is poured back. The quarter never holds a known person.
- **Moving away** makes a known person `Kept`: same `Who`, own death, own children, wherever they go. Looked at again there, they are in the ward drawn.
- **Growing and shrinking** move heads between quarters, wards stay whole. Ward and quarter keep their numbers for good; an emptied one is a ruin with a number.

## 3. Why places grow
**[hist]** 80 to 90 % farmed until about 1700, a third in England by 1850, 1 to 3 % now. Corn doubled in price after some 150 to 400 km by cart; rivers cost a fifth, the sea a twentieth or less; rail a tenth of carts. Cities buried more than they bore until clean water (1850 to 1900) and lived on comers. Rome, Edo, Beijing and Paris grew on dues, rents and courts.
**Ours:** a farmer brings in 1.19 t and feeds 4.3 [code, est], so 58 % of hands are free already. Land and carrying bind, not labour.

**Four rules, all small:**
1. **No work, no wedding; no work, off you go.** Hands beyond what fields, livings and paid craft use marry at the present 0.4 and leave. *This makes cities:* villages stop before they eat their surplus. Largest to middle 10 to 73 at year 1,000 in 8 seeds, middle village 200 to 450; without moving or trade no city in 1,500 years, in 0 of 16 runs even with 1,000 ha [toy].
2. **They go somewhere.** A band weighs up to 24 known neighbours: paid work there, food price there, safety (raid, fever, fire in 12 years), kin there (heads that left us for it), less the way. Nothing better: found a village, as now. Nobody goes "beyond" on a planet.
3. **Craft is paid by those who are fed.** Silver earned with food buys cloth and iron where it is cheapest by way. The boundless buyer beyond the map (0.45 pence a minute) ends on the planet; the lone valley keeps it.
4. **Fields end where the walk does.** A place may clear what lies within 2 km (gentle share x 1,257 ha, about 600 ha), slowly, the farther the worse. Not more: with 1,000 ha and the crafts below, cities of year 1,000 sank to 5,000 by year 1,500 in 3 of 3 seeds and villages swelled to 1,600; with 600 they grew on [toy]. **So a craft that asks for more hands on the land shrinks cities, one that spares hands makes them.** A people of the desert or snow keeps its livings.

**Brakes:** the way (corn doubles after 300 km on foot, 600 by cart [code, est]); fever, deaths rising with people per hectare from 1,500 heads on; room: nobody lives more than an hour from work, on foot 50 km2, a million people at 200 a hectare. **Before machines 10,000 sites feed about 8 million** [est]; a megacity eats 2.7 million t, more than all their corn: impossible. With five times the yield and rail opening three times the fields 115 million, and possible.

**Ten crafts,** rows as in M8, kinds of work, 12 years' memories, no dice, never "needs another craft":
| Craft | Needs (12 years) | At hand | Changes |
|---|---|---|---|
| Field turns | all land cleared, 5 years; workless | valley or woods soil, or a herd | a farmer 1.2 to 1.8 t, yield +50 % |
| Canal and quay | loads whose way cost more than the corn, 4 years | river of 100 m3/s or a coast, 300 people | loads by water at a tenth |
| Mains and drains | fever in two quarters or two years | a spring above the town, 5,000 people | crowd deaths -80 % |
| Mill halls | orders unmet and workless hands in one year, 3 times | a fall of water, or coal | a craftsman makes 3 times as much |
| Engine | pits flooded or timber dear, 4 years | coal or ore within a day, 5,000 who buy iron | mill halls anywhere, twice as strong |
| Rail | 20,000 loads a year on one road, way cost as above | ore or coal, a road that stands | loads at a 25th; fields within a day of a stop count as near |
| Field machines | corn lost for want of hands, 3 years | flat land, a quay or stop | a farmer 1.8 to 12 t |
| Made dung | yield falling on well kept fields, 5 years | coal, or a harbour | yield x 2.5 |
| Hospital | children dead, not of hunger, over a third, 6 years | 20,000 people | child risk x 0.4, fever x 0.3 |
| Wires | work ended by dark, quarters over an hour from work | falls or coal, 50,000 people | night light; an hour reaches 15 km: room for 10 million |

They travel like M8's crafts, along ways, kin and exile, and are lost when nobody keeps them for 30 years. Timber gets a price for "timber dear" and no other book.
**Names afterwards,** by a pure function with no effect: *town* 2,000 heads, under half of hands in the fields, a third of the food from others; *city* 20,000; *metropolis* 1 million; *megacity* 10 million; *capital* the root of a bond of five or more, at any size. It lives on M8's dues: they arrive as loads and draw comers by rule 1.

## 4. How it goes wrong
| What | By which rule | Cites |
|---|---|---|
| Famine | a way cut by war, flood, a fallen bridge or a bond: price, then the poor band starves, then leaves | the cut, the missing loads |
| Fire | chance by houses a hectare and drought (M6's fire), one quarter after another until water or a wide street | drought or raid |
| Plague | comes with a load, one quarter first, then its partners | the load |
| Flight | rule 2 with safety below a third of home's neighbours | raid, fever, fire |
| Capital moved | the root falls or a richer village stands above it: dues stop, courts leave by rule 1 | M8's bond events |
| Shrinking | the poorest, outermost quarter empties first; houses fall after 30 years, fields return | the leavings |
| Ruins | a site keeps `Ruin { ended, houses }`, 16 bytes; new founders prefer it (cleared land, stone) and build on top | the ruin's end |

New events: `WentTo`/`CameFrom` (one a year and pair, on both books, citing work, price, kin or danger), `QuarterBegun`, `QuarterBurnt`, `QuarterLeft`, `YearCounted`. Head counts in `u32` everywhere, no exception.

## 5. What the player sees and does
**Five moments, each stopping the clock once if the place is followed:** the 121st house, outside the old ring; the first year a third of the bread comes by road ("Town"); the fever or fire that takes a quarter; the first smoke of an engine and, later, lights at night from orbit; the crown leaves, or the first quarter falls empty.
**The god in a city:** rain helps its corn lands, not its streets: find who feeds it. New: *Quench* (a burning quarter), *Keep the way* (one bridge or pass for a season), *Calm* on one quarter. Prices are by head, favour is by head: a city is neither a gold mine nor out of reach. *Anoint* reaches the head of a bond and through it all that owe.
**Not drowned:** prayers come by quarter as one line ("The Tanners' quarter, 4,000, asks for bread"), one open a quarter, five a settlement, the direst first. One known person stands for each. Names at the top of a city are at most twelve.

## 6. How it is drawn
Input is one thing, made by the simulation, `Growth`, **at most 2.6 KB** a settlement:
- `Grown` x up to 64, 32 bytes: id, founded, left, burnt; bearing, from and to metres; houses, lived in, empty; which way it grew along; shares of the three bands; era of its building.
- `Arm` x up to 16, 16 bytes: a way really used, where to, since when, grade. `Mark` x up to 32, 8 bytes: wall, quay, bridge, stop, shrine, palace.

**House n of quarter q stands where `place(q, n)` says**, a pure function that only looks at houses before n: so building more moves nobody. Quarter 0 is the 120 plots of today. New ones begin at the end of the busiest arm: streets are old ways; between arms fields stay until filled. Style is the land's `Ways` table, bent by era (wood, stone, brick); worn by age; empty ones dark, then roofless, then grass.

| From | Shown | Cost [est] |
|---|---|---|
| Orbit | grey by people a km2, light by people after dusk, more with Wires; in the planet's own texture | nothing new |
| 5 km | blocks of 100 m, a box and a roof a house, instanced: at most 100,000 x 20 triangles | 2 M triangles, 4 MB |
| 300 m | today's far houses within 600 m, blocks beyond | 3,000 x 300 = 1 M |
| Street | one ward in full as today: near houses, people, animals; neighbours far houses, passers-by from counts | today's village + 25 % |

Budget 16.6 ms and under 4 GB on the RX 6650 XT: `needs-human`. If it fails, 100,000 becomes 40,000 and the rest a texture. Counts drawn are marked `approximate`; carts seen are loads of that day.

## 7. When, and how long one waits
Years are [toy, 8 seeds] with 5 % of the workless leaving a year, in brackets for 2 and 10 %; the code's own chance of leaving is higher still (2 to 5 % a *month*). Dates are guesses, the order is not.
| First | Year | At 5 years a second |
|---|---|---|
| place of 1,000 | 290 to 370 | before the player comes |
| town | 555 to 965 (485 to 1,435, one never) | 40 s to 2 min after coming |
| city | 1,055 to 1,335 (885 to never) | 2.5 to 3.5 min |
| metropolis | from 2,200, only with machines | 6 to 10 min |
| megacity | 3,000 to 6,000, or never [est]: needs a planet of 100 million | 10 to 20 min |

**Today no player would ever see it:** the fastest speed is 100 hours a minute, 86 minutes a year; the engine itself could do 17 years a second at 100 villages, 4 at 450 [est from log]. New: on the planet 1, 5 and 25 years a second, no faster than it runs, slowing for moments. 25 needs section 2.
**A new game** begins with the peoples settling, truly simulated and logged, while the planet is shown being made, until the first place has 1,000 people (at most 600 years; 12 s today, 1 s with quarters). There the god wakes: villages, no town, a history one can ask. "From the first fire" stays as a choice. An evening at 1 year a second is 10,000 years.

## 8. Work
**In which order, so that nothing of `m7/found` is lost:** (a) it finishes and merges as it is, W3 with 1,000 villages in `Counts`. (b) Rules 1 to 4 on `Counts`, 450 villages: W5 is decided there. (c) `Quarters` as a third `Life` beside `Full` and `Coarse`; the continent talks to all through what it reads today (`Outlook`, wishes to leave, heads, a load in or out). (d) C1 to C3 green: unwatched villages switch, `Counts` stays as the ward level and the yardstick. (e) Second quarters, then crafts and falls. Founding, ways, loads, citing and looking are kept; only the inside of an unseen village is replaced.

First the orchestrator, one commit: `Life::Quarters`, `u32` heads, the events, empty `Quarter`, `Growth`, save version. It alone owns `lib, coarse, coarse/log, settlements, continent, events, commands, world, save, ids`.
| Package | Owns | Gates |
|---|---|---|
| P1 Quarters | `quarters/{mod,year,people,bands}.rs`, `tests/quarters.rs`, `kepler-cli/src/compare.rs` | C1, C2 |
| P2 Who | `quarters/{draw,ward,kept}.rs`, `coarse/look.rs`, `tests/who.rs`; works on tables made by hand until P1 is there | C3 |
| P3 Moves | `continent/{moves,trade}.rs`, `coarse/{folk,found,trade}.rs`, `planet/room.rs`, `tests/cities.rs` | C4, C5 |
| P4 Shown | `growth.rs`; `kepler-view/src/city/*`, planet speeds and start | C8, C9 |
| P5 after P3 and M8 | `cities.rs` (names, ten crafts), `quarters/{fever,fire}.rs`, powers, `tests/falls.rs` | C6, C7 |

**First slice to play** (P3, a grey-box P4, no quarters): one continent, rules 1 to 4, 5 years a second. Do places empty and one fill, and can you say why? If that bores, stop here.

## 9. The assumption that sinks it, and the hour that tests it
**That three bands carry hunger as seventy homes do.** Hunger kills in the tail: average the homes, and either nobody starves or a whole band does. Then 10,000 settlements and megacities are both gone.
*Test, 40 lines, no new model:* in `Counts`, after each month, set pantry, purse, days short and idle, hunger and health in every home to the mean of its third (remainder to the first, so books stay exact). Run E2b's 200 seeds x 4 lands x 100 years with and without, against the full numbers in `cmp200.log`: about 4 minutes of processor time. All 12 lines within 10 and 25 %: build it. Only hunger deaths off: try six bands (+100 bytes). Still off: stop and think. A pass is no proof (days are still days there), a failure is one.
**Second, half a day, before P4:** rule 1 on 450 villages. It carries section 3, only a toy speaks for it, and there the city's life hangs on how much land a village may clear (rule 4).

## 10. Cut, and what would make this stupid
**Cut:** water and firewood books, rents, banks, classes beyond three bands, suburbs, traffic, sewers one sees, planes, nuclear, interiors, city laws, planning by hand, a view of all wards.
**Stupid:** a bar that fills to "City"; a town for having waited; all villages grown alike; a megacity on every planet; a city no more than a bigger number; streets laid as a grid from above; a house that jumps when the next is built; prayers by the thousand; a fall nobody can explain; and calling a farming village of 3,000 a town.
