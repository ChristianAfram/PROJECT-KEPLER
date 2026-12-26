# KEPLER milestone 5 and the planet engine: what every agent needs to know

KEPLER is a living-world god game in Rust: `kepler-sim` (pure, deterministic), `kepler-cli`, `kepler-view` (Bevy =0.20.1, a
read-only client). Four lands live on one clock, joined by roads. 1.1 is finished. Read in your worktree: `docs/PLAN.md`,
`docs/adr/0006-a-planet-of-gods.md`, the tables "Milestone 5" and "The planet engine" in `docs/GATES.md`, then only the files your task needs.

**The "Laws", "Rules of work", "Pictures" and "Report back" sections of `/home/user/wt/BRIEF_M4.md` hold here word for word** (read
them; its "foundation" section describes 1.1). These differ: gates are B1..B7 and E1..E4; up to 4 agents share 4 cores; sim agents may
use `--release` for long tests (debug is far too slow for centuries).

## Save time
- Commit early in small steps. Run only your own tests while writing, the whole crate once at the end.
- Split slow independent tests over at most 2 threads or processes. A measuring script ends in about a minute.
- Do not explore broadly or polish beyond the acceptance list. If something fails twice for a reason you cannot find, stop and report.

## The design of Faith, fixed so that all parts fit
- Gods are optional in a world: `World::gods: Option<Gods>`. `None` = exactly 1.1, same hash. Old saves open as `None`.
- Two gods: `God::You`, `God::Rival`. Each land keeps its own account of favour for each god; a power is paid from the land it acts on.
- Every person holds for each god `trust` and `fear` in permille (0..=1000), each with the event that last changed it.
- A `Credited` event says: what happened, which god is thought to have done it, by whom (person or whole village), as thanks or as
  blame, and `right`: whether the log agrees. People judge only by what they saw; `right` is for the player and the tests, no person knows it.
- Favour flows in from logged acts (prayer, thanks, offerings) and out through powers. An offering takes real food through the food ledger.
- The rival's deeds are the same `Command`s at the same prices, logged as the rival's and citing what moved it.
- Shrines stand to one god, are built of trust or of fear, and fall to ruin when nobody comes.
- A god without a believer in any land for a year has lost.
