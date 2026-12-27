# Status

`real` simulated as described · `approximate` a deliberate simplification · `mocked` · `planned` · `needs-human`

| Feature | State | Note |
|---|---|---|
| Clock, calendar, scheduler | real | Year is 12 x 30 days |
| Ledgers for food, water, money, people | real | Double entry, enforced by types |
| Event graph and `why` | real | |
| Commands: drought, cold, fair weather, rain, grain, money, open stores, settlers | real | Logged with their consequences. What is given is entered in the ledgers as a gift |
| Fever | approximate | The player chooses the severity. One draw per person and fever decides whether it strikes them, on which of 30 days and for how long; nobody infects anybody. Severity, age, hunger and health set the risk of dying. Severity 1, 2 and 3 kill 1.7 to 1.9, 5.7 to 5.9 and 13.8 to 14.9 % of a village, by land, over 40 seeds in each |
| Pointed powers: strike, heal, inspire | real | Logged with what follows. A stroke may fail to set a house alight. A whispered idea goes before the village's own, but is built only when nothing stands in its way |
| Two gods, favour and prices | real | On `main` since 1.2. Every power is paid from favour in a ledger; the rival pays the same prices and may use only what the player can see |
| Belief: trust and fear per person, thanks and blame, lost faith | real | On `main` since 1.2. People judge by what they saw and may be wrong. In 1.2 the rival mostly gives grain and silver; since 1.3 it has eleven kinds of deeds, none over 60 %, and in some worlds rules by fear. Who wins against a kind player is close to a coin toss |
| Shrines and feasts | approximate | Built by the village's own labour, feasts eaten from its store. No walk to a shrine is simulated: it counts as visited while enough people hold the feeling. A mended shrine is not logged |
| Who stands praying at a shrine, who gathers at a feast, which shrine shows the offerings | approximate | The sim sends people to the shrine or the square at 20:00 on days of prayer and the viewer draws exactly these; that some kneel (trust) and some bow (fear) is the viewer's, with the standing figure sunk or tipped. Feasts and which shrine shows the offerings are the viewer's choice. How it looks and runs with 130 people at a shrine is `needs-human` |
| Ties, feuds and stories | approximate | In 1.3. On in every new game of the viewer, off by default in the command line. Courting, love and marriage only between two free people of 18 to 45 who are not close kin, checked every month in 40 centuries (T6); great-aunts, great-uncles and cousins once removed do not count as close kin. With gods and ties both on all gates are green; gates that order powers run there with ties but without gods, because powers cost favour. "Side by side" means the same trade and age, not the same spot; where taken-in guests sleep is not simulated; a feud has no violence; ties stay in the land somebody leaves |
| Friends and foes seen together | approximate | Decoration driven by real ties: the viewer stands idle friends together and keeps feuding houses apart; the sim places nobody beside anybody. How it looks on a real GPU is `needs-human` |
| Counted settlements (the planet engine) | approximate | On `kepler/engine`. Totals by home instead of days of single people; true to the full model over 200 seeds a land (E2b), not over ten (E2, see `BLOCKERS.md` B4). Gods and ties are counted too on `m7/belief`. On `m7/found` villages found others, trade by loads and lose people to each other (W2, W6); climate has sharp borders every 360 km, loads arrive the day they leave, no boats |
| Large settlements with joined homes | approximate | On `m8/quarters`, behind `bench --keep`, in no game yet. Above 400 homes one kept home stands for several. At 32 villages' size residents are within 2.3 %, but over 1,000 years hunger kills about 24 % too many in the valley, 10 to 11 % in desert and snow, 2 % in the woods (`BLOCKERS.md` B8) |
| The planet seen from orbit to 1 km | approximate | On `m7/globe`. Land, height, rivers, coast, snow and woods come from the simulation; gullies, single trees, dunes, clouds and beaches are invented detail that follows them. The flight into a village is `planned` (W7). Look and 60 fps are `needs-human` |
| Towns and cities | planned | On `m8/city` street plans are drawn from invented histories; no village of the simulation has grown into a town yet |
| Square, yards and wear of houses | approximate | On `m7/yards`. They follow people, houses, years, trade and silver of the simulation; which stone or tool lies where is decoration. Frame time at `High` is `needs-human` |
| Belief in counted villages | approximate | On `m7/belief`. Trust and fear as mean and spread, what is held of one god independent of the other; gods act at month ends, no feasts, what touches a single house is not told. Six of 384 compared shares are more than 10 points off, and a god is forgotten 1.4 years later than in full villages |
| Weather, soil and river | real | Regimes, hourly rain and temperature. Water moves between a few lumped buckets for the whole valley: `approximate` |
| Homelands: valley, desert, woods, snow | real | Same systems, other numbers. One per world, or all four joined by roads (`--land all`). The numbers are chosen to balance, not measured from real places |
| Winter, snow cover, meltwater | real | One lumped snowpack; an early or late winter is an event |
| Far mountains that feed the desert river | approximate | Beyond the map: a yearly curve scaled by the regime, logged in the water ledger |
| Game, fish, herds | real | Finite stocks that eat feed, breed, starve in long winters and can be overused. One number per kind for the whole land: `approximate` |
| Nuts and honey, dates | real | Ripen by warmth and water, picked in season, the rest rots |
| Caravans from beyond the map | approximate | Paid from the treasury and logged, but they come on time, with a full load at a fixed price |
| Four lands in one world, on one clock | real | Each lives its day by itself; once a day they exchange. The state is the same on one thread or four |
| Caravans between the lands | real | Go where food is dearer by more than the way costs, from what a village has beyond the next haul and its customary reserve. A village spends at most 15 % of its treasury a month on them, so a poor one can go without while a neighbour has plenty. Food, money and wages move through the ledgers, days under way included |
| The road itself | approximate | A number of days per pair of lands, half as many again in snow or in a dry summer at the oasis; no line on a map, no loss, no robbers. Drivers are paid but stay in the census and at work in their village. Nobody is born, dies or ages into an adult on the way; travellers do eat and hunger |
| Families that move to another land | real | When a store fails, work stops paying or hunger lasts, and another land is better off. With their money, food, hunger and kin, days later. Those who find no house or no welcome go home the same way and, if the store there is still low, on beyond the map |
| Who somebody is across the lands | real | Land of birth and number, for life; `Realm::find` gives the one entry where they live |
| Customs that travel | approximate | Newcomers show one custom of their old land; a year in which they did counts as one lesson towards it. No single teacher |
| Customs that change: sharing, stores, hearth, newcomers, rest, sparing | real | Every people starts alike; what it lives through moves its ways, each change with its causes and an effect on the numbers. `--customs fixed` holds them still |
| How a custom changes | approximate | The village as a whole changes its ways, by counting the years that spoke for and against. No single person holds, argues or teaches a custom. The weights are chosen, not measured |
| Names: each people has its own | approximate | Lists that sound like such lands, for no real people. Who moves keeps the family name; children are called as people are where they are born. Worlds from 1.0 keep their names |
| Works: eight kinds a village builds | real | Begun because of what was lived through, as the idea of one named person, for money and hours of labour. Each changes one or two numbers of the systems, wears, is mended or falls to ruin. What it cost is in the ledgers. Harvests, sowings, a filled store, herds and second caravans name the works that helped |
| How works are chosen, built and used | approximate | The village as a whole weighs twelve years of memories; nobody argues against an idea, and one that waits five years is forgotten without an event. No event names the healer's house for who did not die, or the hall, mill and smithy for better pay. Who builds is a weekly rota. The channel's water is not taken from the river, a clearing adds 18 % of land whatever its size on the map, and the land's shape does not matter |
| Fire | approximate | Lightning from heavy rain in the warm half of the year, or from the player. A fire is over in a moment, nobody fights it, and only in a drought does it leap, to at most three houses within 40 m. Those who lost a house lose some health and rebuild it; that they sleep at the neighbours' is told, not simulated. In the desert it hardly ever strikes |
| Worlds from version 1.0 | real | Go on from where they were left, and begin to build that day. Their years before can still be lived again |
| Growth | real | Nothing adds people: more land, food and work let more live, stay and come. Mean residents over a century about double, with hunger in every run (`docs/GATES.md`, W1 and W2) |
| Fields, sowing, harvest | real | One crop, all fields share one growth value |
| Economy: price, wages, rations, relief | real | One granary, one good |
| The world beyond the map | approximate | Still an outside world, with one land or four: buys grain and craft without limit at a fixed price, sells goods and caravans of grain, sends settlers, takes in who leaves. Only the four lands and the roads between them are simulated |
| People: routine, meals, hunger, health | real | Hourly, everyone in the valley |
| People away | approximate | Only age and die by background risk; those events are tagged. On return hunger is reset and health is at least 750 |
| Births, marriages, deaths, coming of age | real | Monthly |
| Leaving, arriving, returning, resettling | real | What newcomers bring is logged as `CarriedIn` |
| Save, load, branches, diff | real | |
| CLI | real | |
| Speed on the target CPU (G5) | needs-human | under 6 s per 100 years for one land and under 10 s for all four on the build machine. Command in `docs/PERFORMANCE.md` |

## Viewer (`kepler-view`)

| Feature | State | Note |
|---|---|---|
| Homelands (`--land`) | approximate | The world and its terrain are the sim's. Each has its own ground, plants, houses and air; dunes are painted light and shade on the sim's plain, and drifts likewise. Each has a people of its own build, skin, clothes and dyes, which are our choice and not measured from any real people. Hunters dress as woodcutters, fishers and herders as farmers; fishers stand on the river bank, herders in the fields. The feed tells winters, food won, scarce stocks and caravans |
| A world of four lands | real | What the viewer opens, unless `--alone`. One land is on screen at a time (top bar or F1 to F4), all four and the road live on. Causes, consequences and people who moved are linked across the lands, the village page lists what is on the road. A change of land stalls the picture for one or two seconds on the build machine, behind a dark panel that stays until everything is drawn, or for 30 seconds at most; time stands still meanwhile; `needs-human` on the player's |
| Interface sounds and music | approximate | Synthesised by `scripts/sounds.py`. Music is three short pieces, not composed by anybody |
| Terrain, river, fields, forest | real | From the sim's valley. River width, speed and mud follow its level, the fields its crop and harvest, woodland its cover. Single trees, hedges, orchards, stumps, the river's shore and hills between grid points are decoration |
| Grass, flowers, leaves, wind | approximate | Colour, height, bloom, leaf fall and bare crowns follow the sim's month and soil dryness by a table, not a simulated plant. Wind is decoration: the sim has none |
| Snow in the picture | approximate | In the woods and the fells the snow that lies is the sim's snowpack, one depth for the whole land. The valley has none in the sim and is whitened below freezing in winter. What falls is drawn and called snow below freezing, never in the desert |
| Sun, daylight, cloud, rain | real | Follow sim time, cloud cover and hourly rain. Cloud shapes, morning mist, puddles, moon and stars are decoration |
| Village | real | One house per home plot; empty plots are told by the sim. The grain column's fill is the stock. Windows light when someone is up at home after dark, chimneys smoke at the household's meals. House looks, yards, paths and lamps are decoration |
| Works and burnt houses in the picture | approximate | Which stand, how far they are, worn or ruined, and who is at the site is the sim's. How they look, the steps of building, heaps, stumps and where a builder stands is drawn. Flames show for six hours on what the sim says burned, a struck work only smokes |
| Animals | approximate | One reindeer is drawn for 2 t of the herd, one deer for 5 t of game. Sheep, cattle, goats, pigs, camels, hens, dogs and birds are decoration, and so are the places and ways of all animals |
| Lightning in the picture | approximate | A bolt falls where the sim says it struck, if that was seen at normal speed. Its shape, and distant flashes in a downpour, are decoration |
| People | approximate | One figure per resident, at the place the sim gives for the hour just past, so up to an hour late. The walk between places, the exact spot and the pace are drawn by the viewer. Sex, age and occupation choose body, clothes and tool, the activity chooses the motion; faces, dyes and hair are decoration by id. Who moves to another land keeps their build, but takes on the body, dress and colours of the people there. Hungry people are pale and thin, weak ones stoop or sit |
| Time controls and skips | real | More ticks, never faster animation |
| Inspector: person, household, village, event | real | |
| Event feed with cause chains | real | Repeated events on one day are grouped. Folded it shows the last four. Deaths away from the valley have their own row, marked approximate |
| Powers over a whole land: nine buttons (three more are pointed, see above) | real | Sent as logged commands |
| Pages of works, ideas and burnt houses | real | What a work gives and what an idea waits for is asked of the sim |
| What if: compare with a copy | real | Runs a real branch in the background, the valley is untouched |
| Windows build | real | Built in CI. The release workflow also starts it there for 60 frames. Nobody has played it |
| 60 fps at 1080p within budget (H1) | needs-human | `docs/PERFORMANCE.md` |
| Feels alive for ten minutes (H2) | needs-human | `docs/PERFORMANCE.md` |
| Title, worlds, settings, keys, help, hints | real | Any number of worlds, saved every few minutes, on closing and by hand, each with the save before it. The world behind the title is never kept |
| Going back to a day | real | The world is founded again and its commands repeated up to that day. The years since then stay on disk as a world of their own |
| Sound of weather, water, animals and work | approximate | Which sound and how loud follows the sim's rain, wind by height, season, hour, land, river, meals and who is at work. Single strokes, calls and thunder and their moments are chance. Recordings are CC0, some of American birds |
| How it sounds (H3) | needs-human | Nobody has listened to it: made and checked by numbers only |
| How it plays (H4) | needs-human | Menus were clicked and typed through on a virtual screen, not by a person |
| Tracks, travellers, signposts | approximate | Who is under way, how many and how full their carts are is the sim's. The course of the tracks, the pace, the 3 to 6 drivers and where along the way a figure walks are drawn. Travellers wear the clothes of the land on screen and carry no lights |
| Map | approximate | Every journey and its share of the way is the sim's, which knows ways as days only: where the lands lie and how the ways bend is drawn |
| Chronicle | real | Read from the log and the month rows, every number and named person cited. "It began after" gives the most telling cause within eight links, not the only one. What ended a hunger is told only where the log shows it, in about six of ten. A command "played a part in" all that descends from it. Ten-year counts leave out deaths away |
| Title, first views, flight on arrival | approximate | The places and the weather are the sim's, the view is composed. Behind the title it is always evening. The flight is left out with "less motion" |
| Mist, reeds, riverside thickets, patches and dips in the pasture | approximate | Decoration. Mist follows hour and weather, reeds the river's level |
| How it moves: flight, camera, fades | needs-human | Seen as single pictures only, on a machine without a graphics card |
| Interface size | real | Grows with the window. 120 % is the most on a wide screen, 100 % at 1280 x 720: beyond that the panels would cover each other |
| Aims | real | Measured from the state. No reward but the notice |
