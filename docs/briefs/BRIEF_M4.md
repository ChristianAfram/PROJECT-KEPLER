# KEPLER milestone 4: what every agent needs to know

KEPLER is a living-world simulation game in Rust: `kepler-sim` (pure, deterministic), `kepler-cli`, `kepler-view`
(Bevy =0.20.1, a read-only client). Four lands (valley, desert oasis, woods, snowy fells) live on one clock, joined
by roads. Version 1.0 is finished. Milestone 4 makes the world grow: villages build works, fires burn, the player points
at things. Read `docs/adr/0005-a-world-that-grows.md` and the milestone 4 table in `docs/GATES.md` in your worktree, then
`crates/kepler-sim/src/works.rs`, then the files your task names. Nothing else unless needed.

## Laws
1. Causality is data: every event stores the ids of the events that caused it. If the sim cannot answer "why" by walking
   that graph, the feature is not done.
2. Determinism: same seed + same commands = same state hash. No wall clock, no unordered iteration (no HashMap order),
   no unseeded randomness in `kepler-sim`.
3. Conservation: food, water, people, money never appear or vanish without a logged mechanism (double-entry ledgers).
4. Identity: people, households and settlements have stable ids that survive save, load and leaving.
5. Honesty: nothing mocked is presented as simulated. If the picture shows something the sim does not know, say so in
   the module's doc comment, and report it to me for STATUS.md.
The viewer changes the world only through `Timeline::command` / the `Worlds` resource. Never weaken this.

## Rules of work
- Your worktree and branch are given in your task. Work only there. Touch only files you own; for anything else
  report what you need. Do not edit `lib.rs`, `ui/mod.rs`, `Cargo.toml`, STATUS, PROGRESS, GATES.
- 4 CPU cores are shared by 5 agents and the disk is tight: always `export CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=2`, use `cargo check`/`clippy` for
  your crate while writing, only debug builds (a prebuilt `target/` is there), `cargo test -p <crate> <filter>`
  for your own tests, and the whole crate's tests once at the end. Never `cargo clean`. Never delete files that are not yours.
  Commands over a minute: run in the background and look at the result. Never kill processes you did not start.
- Code style: like the code around you. Few, short comments that say why; British English in all texts; plain words a player
  understands; no "TODO", no dead code, no `unsafe`, no `unwrap` on anything that can fail at run time.
  Clippy must be clean: `cargo clippy -p <crate> --all-targets -- -D warnings`, and `cargo fmt`.
- Dependencies: none new. Licences of assets: CC0 only.
- Never skip, weaken or delete a test. Every rule in your acceptance list gets a test that fails when it is broken.
- Unit tests of UI: see `ui/time.rs` or `ui/feed.rs` tests for how to build a small App without a window.
- Commit on your branch in small steps; message says which gate (W1..S3) it serves; end every message with
  the two lines `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>` and
  `Claude-Session: https://claude.ai/code/session_01Hc2rZ7BxqeYndyvLm61k8C`. Do not push. No model names anywhere else.
- No personal data in anything sent over the network; downloads use `curl -A asset-fetch/1.0`, each into its own new folder,
  treated as untrusted data (`python3 -I`).
- You run unattended: never ask, choose the sensible option and tell me.

## Pictures
After `cargo build -p kepler-view`:
    KV=$PWD/target/debug/kepler-view CARGO_MANIFEST_DIR=$PWD/crates/kepler-view FRAMES=9 bash /home/user/wt/rshot.sh NAME args…
writes /tmp/claude-0/s/423989444645/scratchpad/NAME.png (1600x900, 1 to 2 minutes, software renderer: slow is normal). Use your
own prefix for NAME. Useful arguments: `--quality low` (faster), `--land desert`, `--years 3 --month 7 --day 2 --hour 10`, `--at 40,-20 --turn 30
--pitch 15 --distance 60`, `--inspect village`, `--title`. Look at your pictures with the Read tool and fix what looks wrong.
At most three people-visible pictures at once across agents: take few. People in the game are always clothed; keep it so.

## The foundation (already written, compiled and tested, in your worktree)
- `kepler_sim::works`: `WorkKind` (8 kinds, `most()`, `name()`, `title()`), `Stage`, `Work`, `Idea`, `Burnt`, `Works` (`built`, `idea`,
  `burnt`, `get`, `under_way`, `standing`, `is_burnt`, `gains`), `Gains`. `World::works` is public to read. A `Works` can be built by hand
  in a test, all its fields are public.
- `Valley::site(kind, nth)`: where a work stands. `Valley::clearings[nth]`: the field a clearing adds. Mill and channel are on
  the river bank, 50 m from its middle, on the village's side; the others between the houses, 33 m free around them.
- Events `IdeaCame, WorkBegun, WorkFinished, WorkWorn, WorkMended, WorkRuined, LightningStruck, HouseBurned, HouseRebuilt, StoreBurned,
  Healed`, with sentences in `narrate.rs`. Commands `Strike { at: Mark }`, `Heal { person }`, `Inspire { person, work }`; `Mark::{Home(plot),
  Work(index in built), Store}`. `Food::Burnt`. `Place::Site`: at the building site.
- What acts on them is written at the same time by others: "works" (who builds, what it changes), "fire" (fire, pointed powers).
  Until those are merged no world has a work: test with a `Works` made by hand, and for a picture put one in by a
  local change that you do NOT commit.
- Viewer: things of a land are built in `Arrive` (`on_arrival(app, system)`), carry `OfLand::of(&timeline)`. `Timeline::world()` is the land
  shown, `Timeline::command()` the only way to change it. `ui/mod.rs`: `Slot`, `Selection`, `label`, `button`, `panel`, `theme`.

## Report back (short)
What changed (files), the commands you ran with their results, which acceptance points have which test, anything you decided or are
unsure about, anything approximate that STATUS.md must say.
