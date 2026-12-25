# Blockers

**B3, open since 24 December 2026: this session may not push tags.** The push of `v1.0.0` was answered with
403, three times out of three, while branches pass. Version 1.1 takes its place, so one release is enough. Needed
from the human once 1.1 is in `main`: on GitHub, Releases, Draft a new release, tag `v1.1.0` on `main`, Publish.
The `release` workflow then builds both downloads and adds them. (For 1.0 as well: tag `v1.0.0` on commit
`67aacba`, not on `main`, because the workflow compares the tag with the version in `Cargo.toml`.)

B1 (MIT-0) was settled on 24 December 2026, see `docs/adr/0001-allow-mit-0.md`. B2 (GitHub ran no jobs for want
of paid minutes) was settled the same day: the human made the repository public.
