# Status

`real` simulated as described · `approximate` a deliberate simplification · `mocked` · `planned` · `needs-human`

| Feature | State | Note |
|---|---|---|
| Clock, calendar, scheduler | real | Year is 12 x 30 days |
| Ledgers for food, water, money, people | real | Double entry, enforced by types |
| Event graph and `why` | real | |
| Commands | real | |
| Weather, soil and river | real | Regimes, hourly rain and temperature. Water moves between a few lumped buckets for the whole valley: `approximate` |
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
