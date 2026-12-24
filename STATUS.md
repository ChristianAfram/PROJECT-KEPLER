# Status

`real` simulated as described · `approximate` a deliberate simplification · `mocked` · `planned` · `needs-human`

| Feature | State | Note |
|---|---|---|
| Clock, calendar, scheduler | real | Year is 12 x 30 days |
| Ledgers for food, water, money, people | real | Double entry, enforced by types |
| Event graph and `why` | real | |
| Commands | real | |
| Weather, soil and river | real | Regimes, hourly rain and temperature. Water moves between a few lumped buckets for the whole valley: `approximate` |
| Homelands: valley, desert, woods, snow | real | One per world, chosen at the founding. Same systems, other numbers. Several in one world: `planned`. The numbers are chosen to balance, not measured from real places |
| Winter, snow cover, meltwater | real | One lumped snowpack; an early or late winter is an event |
| Far mountains that feed the desert river | approximate | Beyond the map: a yearly curve scaled by the regime, logged in the water ledger |
| Game, fish, herds | real | Finite stocks that eat feed, breed, starve in long winters and can be overused. One number per kind for the whole land: `approximate` |
| Nuts and honey, dates | real | Ripen by warmth and water, picked in season, the rest rots |
| Caravans | approximate | Paid from the treasury and logged, but they come from beyond the map, on time, with a full load at a fixed price |
| Customs that change: sharing, stores, hearth, newcomers, rest, sparing | real | Every people starts alike; what it lives through moves its ways, each change with its causes and an effect on the numbers. `--customs fixed` holds them still |
| How a custom changes | approximate | The village as a whole changes its ways, by counting the years that spoke for and against. No single person holds, argues or teaches a custom. The weights are chosen, not measured |
| Fields, sowing, harvest | real | One crop, all fields share one growth value |
| Economy: price, wages, rations, relief | real | One granary, one good |
| The world outside the valley | approximate | Buys grain and craft without limit at a fixed price, sells goods, sends settlers |
| People: routine, meals, hunger, health | real | Hourly, everyone in the valley |
| People away | approximate | Only age and die by background risk; those events are tagged. On return hunger is reset and health is at least 750 |
| Births, marriages, deaths, coming of age | real | Monthly |
| Leaving, arriving, returning, resettling | real | What newcomers bring is logged as `CarriedIn` |
| Save, load, branches, diff | real | |
| CLI | real | |
| Speed on the target CPU (G5) | needs-human | under 6 s per 100 years on the build machine. Command in `docs/PERFORMANCE.md` |

## Viewer (`kepler-view`)

| Feature | State | Note |
|---|---|---|
| Homelands (`--land`) | approximate | The world and its terrain are the sim's. Each has its own ground, plants, houses and air; dunes are painted light and shade on the sim's plain, and drifts likewise. Each has a people of its own build, skin, clothes and dyes, which are our choice and not measured from any real people. Hunters dress as woodcutters, fishers and herders as farmers; fishers stand on the river bank, herders in the fields. The feed tells winters, food won, scarce stocks and caravans |
| Several lands in one run (`--all-lands`) | approximate | Four separate worlds advanced on one clock, shown one at a time with the top bar or F1 to F4; they do not yet touch each other. A change of land stalls the picture behind a dark panel for about a second on the build machine |
| Cold command | approximate | CLI only, no button in the viewer |
| Terrain, river, fields, forest | real | From the sim's valley. River width, speed and mud follow its level, the fields its crop and harvest, woodland its cover. Single trees, hedges, orchards, stumps, the river's shore and hills between grid points are decoration |
| Grass, flowers, leaves, wind | approximate | Colour, height, bloom, leaf fall and bare crowns follow the sim's month and soil dryness by a table, not a simulated plant. Wind is decoration: the sim has none |
| Snow | approximate | The sim knows only rain and temperature. Below freezing the viewer shows and calls it snow, and whitens the ground |
| Sun, daylight, cloud, rain | real | Follow sim time, cloud cover and hourly rain. Cloud shapes, morning mist, puddles, moon and stars are decoration |
| Village | real | One house per home plot; empty plots are told by the sim. The grain column's fill is the stock. Windows light when someone is up at home after dark, chimneys smoke at the household's meals. House looks, yards, paths and lamps are decoration |
| People | approximate | One figure per resident, at the place the sim gives for the hour just past, so up to an hour late. The walk between places, the exact spot and the pace are drawn by the viewer. Sex, age and occupation choose body, clothes and tool, the activity chooses the motion; faces, dyes and hair are decoration by id. Hungry people are pale and thin, weak ones stoop or sit |
| Time controls and skips | real | More ticks, never faster animation |
| Inspector: person, household, village, event | real | |
| Event feed with cause chains | real | Repeated events on one day are grouped. Deaths away from the valley have their own row, marked approximate |
| Drought, rain, gift | real | Sent as logged commands |
| What if: compare with a copy | real | Runs a real branch in the background, the valley is untouched |
| Windows build | real | Compiles in CI. Nobody has run it there |
| 60 fps at 1080p within budget (H1) | needs-human | `docs/PERFORMANCE.md` |
| Feels alive for ten minutes (H2) | needs-human | `docs/PERFORMANCE.md` |
