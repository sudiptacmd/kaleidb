## Summary

<!-- What does this change, and why? One or two sentences is enough. -->

## Related issue

<!-- "Fixes #123", "Refs #123", or "None". -->

## Type of change

- [ ] Bug fix
- [ ] New feature
- [ ] Refactor or cleanup (no behavior change)
- [ ] Documentation only
- [ ] Build, CI or release

## How I tested it

<!-- Describe what you ran and on which OS. For example: "pnpm dev and clicked through the grid", "cargo test -p kaleidb-core -- --ignored against the testdb Postgres", "pnpm tauri dev on Ubuntu 24.04". -->

## Screenshots or recordings

<!-- For UI changes, add before and after images. Delete this section otherwise. -->

## Checklist

- [ ] `pnpm check` passes
- [ ] `cargo test --workspace --exclude kaleidb-app` passes (or I explained why not)
- [ ] I ran `cargo fmt` and `cargo clippy` on the Rust changes
- [ ] UI changes use the design tokens in `src/styles/tokens.css`, with no hard-coded colors
- [ ] Changes to shared types (`src/lib/api/types.ts` and `crates/kaleidb-core/src/model.rs`) are mirrored on both sides
- [ ] Docs are updated where behavior a user would notice has changed (README, `docs/INSTALL.md`, `crates/kaleidb-mcp/README.md`)
- [ ] No passwords, tokens or private data appear in code, logs, tests or screenshots
