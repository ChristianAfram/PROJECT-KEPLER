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
| Speed on the target CPU (G5) | needs-human | under 6 s per 100 years on the build machine. Command in `docs/PERFORMANCE.md` (milestone 1) or `kepler-cli bench` |
| Viewer | planned | Milestone 1, pull request open |
