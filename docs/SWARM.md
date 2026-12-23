# Swarm and model routing

The main session is the orchestrator. It writes contracts, hands out tasks, reviews, merges and keeps `PROGRESS.md` current. It writes as little implementation code as possible.

## The shape of the work
Swarming only helps where work is wide. This project has a narrow start and a wide middle.

1. **Serial (orchestrator only):** workspace, `clock`, `events`, `world`, `commands`, and one trait every system implements. Nothing is parallel until these compile and are committed.
2. **Wide (swarm):** the seven systems, the CLI subcommands, the gate tests, CI. One agent per file.
3. **Serial again:** integration, then tuning the feedback loops until the stability gate passes.
4. **Wide again in Milestone 1:** terrain, sky, people rendering, inspector, time controls, event feed.

## Routing table
Pick the cheapest row that fits. Pass model and effort on every spawn.

| Task type | Model | Effort |
|---|---|---|
| Orchestration, contracts, integration, merge review | session model | high |
| Core types: clock, scheduler, event graph, save and branch format | opus | high |
| Determinism bugs, hash mismatches, conservation leaks | opus | high |
| Balancing the food, health and migration loop (gate G4) | opus | high |
| One system implemented from a written contract | sonnet | medium |
| Gate tests and property tests from `docs/GATES.md` | sonnet | medium |
| Bevy viewer features from a written contract | sonnet | medium |
| CLI argument plumbing, CI yaml, `scripts/`, formatting fixes | haiku | low |
| `STATUS.md`, `PROGRESS.md`, ADR write-ups, doc sync | haiku | low |
| Finding things in the repo or in docs | Explore agent, haiku | low |
| Independent review before a milestone PR | opus, fresh context | medium |

Rules of thumb:
- A task with a complete contract and one owned file is a sonnet task, however important the file is.
- A task where the answer is unknown (why hashes diverge, why the population collapses) is an opus task.
- A task with no decisions in it is a haiku task.
- If you cannot write the contract in under 30 lines, the task is too big. Split it.

## Escalation ladder
1. First failure: same model, retry once with the failing output attached.
2. Second failure: one tier up (haiku to sonnet, sonnet to opus), effort one step up, with both failure logs.
3. Opus at high fails twice: orchestrator takes it at max effort once.
4. Still failing: `BLOCKERS.md`, move on.

Never run the same task on the same tier three times.

## Task contract (every spawn gets exactly this)
- Goal in one sentence.
- Files you own. Files you may read. Everything else is off limits.
- The trait or signatures you must satisfy, pasted in full.
- Acceptance: the exact `cargo test` filter or CLI command that must pass.
- The five laws from `CLAUDE.md`, pasted, since subagents start cold.
- Return format: what changed, test output, anything you were unsure about.

## Concurrency
- At most 5 agents running at once. More than that costs more in merge conflicts than it saves.
- Each agent in its own git worktree. One agent per file. Shared files (`Cargo.toml`, `lib.rs`, the scheduler's system list) are edited only by the orchestrator.
- Merge one agent at a time. Run the full test suite after every merge, not just the agent's tests.
- System run order is fixed in the scheduler by the orchestrator. Agents never change it.

## Review
- Before each milestone PR, a fresh opus agent that has not seen the work gets the diff, `docs/GATES.md` and `CLAUDE.md`, and tries to find a law being broken. Its findings are fixed or listed in the PR.
- The orchestrator re-runs every gate itself before marking it green. A subagent saying "tests pass" is not evidence.

## Budget
- Log every spawn in `PROGRESS.md`: task, model, effort, pass or fail.
- If more than a third of spawns in a milestone needed escalation, the contracts are too vague. Stop spawning and rewrite them.
