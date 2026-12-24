# ADR 0001: allow the MIT-0 licence

Status: accepted (the human gave full control in writing, 24 December 2026)

## Context
CLAUDE.md locks the viewer to Bevy and lists the licences we may depend on. The two rules collide:
Bevy 0.20.1 needs `encase`, `encase_derive` and `encase_derive_impl` 0.12.1, which are MIT-0 only.
MIT-0 is not on the list. No Bevy feature set with rendering avoids them.

## Proposal
Add MIT-0 to the list in CLAUDE.md and `deny.toml`. It is the MIT licence with the duty to
reproduce the notice removed, so it asks strictly less of us than MIT, which is already allowed.

## Consequences
- Accepted: the `deny` CI job turns green for the viewer.
- Rejected: Bevy cannot be used, and the locked viewer decision has to change.
- Until decided: `deny` stays red on M1 for these three crates and nothing else.
