# Blockers

## B1: Bevy needs a licence that is not on the allowed list (M1)
- **What:** `cargo deny check` fails on `encase`, `encase_derive`, `encase_derive_impl` 0.12.1 (MIT-0). Every other crate, and advisories, bans and sources, pass.
- **Tried:** trimming Bevy to the features we use. The crates come in through Bevy's renderer itself.
- **Conservative option taken:** no exception was added. The `deny` job stays red on the M1 pull request.
- **Needed:** a yes or no on `docs/adr/0001-allow-mit-0.md`. For yes: add `"MIT-0",` to `allow` in `deny.toml` and MIT-0 to the list in `CLAUDE.md`.
