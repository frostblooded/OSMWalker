# Step workflow config
Repo root: C:\Users\frost\Documents\source\repos\OSMWalker
Languages: Rust

## Commands
- Build: `cargo build`; success when it ends with `Finished` and prints no `error`.
- Tests: `cargo test <filter>`; read the `test result:` lines: `0 failed` in each means pass.
- Lint: `cargo clippy --all-targets` (whole crate; it takes no file list), then `cargo fmt`.
- Open for edit: none
- Add new file: none
- Diff: `git diff -U2 -- <files>`
- Before build: a running `osm_walker.exe` locks `target/debug/osm_walker.exe`; ask before stopping it.

## Code rules
- Style rules: rustfmt only (`cargo fmt`)
- Never edit: none
- Test files: `tests/*.rs`; new tests go in `tests/`, one file per area, testing the `osm_walker` library crate (`src/lib.rs`).
- Code search: Grep
