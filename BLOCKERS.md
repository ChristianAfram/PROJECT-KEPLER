# Blockers

**B2, open since 24 December 2026: GitHub runs no jobs.** Every job of PR #7 was refused before it started:
"recent account payments have failed or your spending limit needs to be increased".
- Tried: nothing can be done from here. A private repository's minutes and payments belong to the account.
- Done instead: every check of CI that needs no Windows ran in the build container, results in `PROGRESS.md`.
- Needed from the human: make the repository public (decided on 24 December, the mail address in 6 commits may be
  seen). Settings, General, Danger Zone, Change visibility: this session may not write repository settings.
- Waiting for it: gate P8 on Windows (the start there ran out of memory once, the fix is unproven), the merge
  of PR #7, tag `v1.0.0`.

B1 (MIT-0) was settled on 24 December 2026, see `docs/adr/0001-allow-mit-0.md`.
