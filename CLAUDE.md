# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project state

OSM Walker is a new, empty Rust app: one crate, `osm_walker` (edition 2024, no dependencies), whose `src/main.rs` prints "Hello, world!". There is no game code, architecture or test suite yet.

## Commands

```powershell
cargo build
cargo run
cargo test
cargo test <test_name>
cargo clippy --all-targets
cargo fmt
```
