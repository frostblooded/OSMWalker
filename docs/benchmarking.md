# Benchmarking OSM Walker

How to measure, profile and speed up frame time, load time and memory.

## Commands

Use these; do not improvise one-off timing scripts when one of them answers the question.

```powershell
cargo frames                          # real app, scripted pan/zoom path, 3 runs each in debug and release; median avg/p95/max table, % vs baseline; exits non-zero when an avg is under 60 fps
cargo frames -- --save-baseline       # same, then writes the results as the new committed baseline
cargo bench                           # criterion: headless benches
cargo bench -- --save-baseline before # criterion: save a named baseline before a change
cargo bench -- --baseline before      # criterion: compare against it after the change
```

The benches of `cargo bench` are the functions in `benches/headless.rs`; run one with `cargo bench -- road_mesh`. The frames baseline (`benches/frames-baseline.json`) is specific to this PC.

Profile with `samply record target/debug/osm_walker.exe` (it needs no admin rights; `samply load` needs `--symbol-dir target/debug`). `iai-callgrind` needs Valgrind and `cargo-flamegraph` an admin shell, so neither is of use on this PC.

## Measure before you claim

- Never state a speed-up or a hot spot without numbers from this session.
- Use the app's bench mode (`OSM_WALKER_BENCH=<file>`): a scripted pan and zoom path with tiles preloaded and vsync off. It writes avg, p95 and max frame ms.
- Run each configuration 3 times and report the median. Note the run-to-run spread.
- Report debug (`cargo run`, the user's normal way to run) and release (`cargo run --release`) separately.
- Make sure `cache/tiles` is warm and the machine is otherwise idle; say so if you could not.
- The only performance goal is 60 fps on average (avg frame time at most 16.7 ms). Report a miss as a bug with the commands and numbers. Give the change against the baseline as information; set no other targets.

## Find where the time goes

- Split the frame by section: time each pass, or skip one at a time and measure the difference.
- Know the floor: an empty frame (clear, swap) costs about 0.5 ms in release. Say when a target is below what the design can reach, and what design change it would need.
- Separate CPU from GPU/driver time: macroquad batches draw calls and flushes at `next_frame`, so per-call timing inside a frame is misleading.

## Usual levers in this codebase

- Build profiles in `Cargo.toml` (opt-level for dev and dependencies).
- Cache per tile and per zoom step instead of per frame: geometry, text widths, label candidates.
- Fewer, larger draw calls: prebuilt meshes, culling by bounding box, no per-frame camera switches.
- No per-frame allocation, string formatting or text measuring in hot loops.
- Mind macroquad limits: u16 mesh indices, 10000 vertices / 5000 indices per draw call.

## Rules

- The look must stay the same unless the task says otherwise. Compare bench screenshots against references taken before the change.
- Remove temporary timers and debug code before you finish.

Report: the before/after table (median avg/p95/max, debug and release), where the time goes, what changed, and what you could not measure.
