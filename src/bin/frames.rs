//! `cargo frames`: runs the app's bench mode 3 times in debug and in release, prints the median
//! frame times against `benches/frames-baseline.json` and exits 1 when an average is over 10% worse.
//! `cargo frames -- --save-baseline` writes the results as the new baseline.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use serde_json::{Value, json};

const RUNS: usize = 3;
const BUILDS: [&str; 2] = ["debug", "release"];
const BASELINE: &str = "benches/frames-baseline.json";
/// An average this much slower than the baseline is a regression.
const MAX_SLOWDOWN: f64 = 0.10;

/// One bench mode result, or the per-metric median of several.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stats {
    avg: f64,
    p95: f64,
    max: f64,
    max_tiles: f64,
}

fn main() -> ExitCode {
    let save = std::env::args().any(|arg| arg == "--save-baseline");
    // The app reads `cache/tiles` relative to where it runs.
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out_dir = root.join("target/frames");
    std::fs::create_dir_all(&out_dir).expect("create target/frames");

    let mut results = Vec::new();

    for build in BUILDS {
        let mut runs = Vec::new();

        for run in 1..=RUNS {
            let out = out_dir.join(format!("{build}-{run}.txt"));
            eprintln!("frames: {build} run {run}/{RUNS}");

            match bench_once(root, build, &out) {
                Ok(stats) => runs.push(stats),
                Err(error) => {
                    eprintln!("frames: {build} run {run} failed: {error}");
                    return ExitCode::FAILURE;
                }
            }
        }

        results.push((build, median(&runs), runs));
    }

    let baseline_path = root.join(BASELINE);
    let baseline: Option<Value> = std::fs::read_to_string(&baseline_path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok());

    println!(
        "\n{:<8} {:>16} {:>16} {:>16} {:>10}   avg of each run",
        "build", "avg ms", "p95 ms", "max ms", "max tiles"
    );
    let mut regressed = Vec::new();
    let mut unusable = Vec::new();

    for (build, stats, runs) in &results {
        let base = baseline
            .as_ref()
            .and_then(|value| stats_from_json(&value[build]));

        if baseline_path.exists() && base.is_none() {
            unusable.push(*build);
        }
        let cell = |now: f64, before: Option<f64>| match before {
            Some(before) => format!("{now:.2} ({:+.1}%)", change(now, before) * 100.0),
            None => format!("{now:.2}"),
        };
        let spread: Vec<String> = runs.iter().map(|run| format!("{:.2}", run.avg)).collect();

        println!(
            "{:<8} {:>16} {:>16} {:>16} {:>10}   {}",
            build,
            cell(stats.avg, base.map(|b| b.avg)),
            cell(stats.p95, base.map(|b| b.p95)),
            cell(stats.max, base.map(|b| b.max)),
            stats.max_tiles,
            spread.join(" / ")
        );

        if base.is_some_and(|base| regressed_avg(stats, &base)) {
            regressed.push(*build);
        }
    }

    if save {
        let json = json!({
            "debug": stats_to_json(&results[0].1),
            "release": stats_to_json(&results[1].1),
        });
        let text = serde_json::to_string_pretty(&json).unwrap() + "\n";
        std::fs::write(&baseline_path, text).expect("write baseline");
        println!("\nSaved baseline to {BASELINE}");
        return ExitCode::SUCCESS;
    }

    if !unusable.is_empty() {
        println!(
            "\nBaseline {BASELINE} is unreadable or has no valid entry for {}; fix it or save a new one.",
            unusable.join(" and ")
        );
        return ExitCode::FAILURE;
    }

    if baseline.is_none() {
        println!("\nNo baseline at {BASELINE}; save one with `cargo frames -- --save-baseline`.");
        return ExitCode::SUCCESS;
    }

    if regressed.is_empty() {
        println!("\nNo regression (median avg within 10% of the baseline).");
        ExitCode::SUCCESS
    } else {
        println!(
            "\nREGRESSION: median avg frame time over 10% worse than the baseline in {}.",
            regressed.join(" and ")
        );
        ExitCode::FAILURE
    }
}

/// Builds the app in `build` (debug or release), runs its bench mode writing to `out`, and reads the result.
fn bench_once(root: &Path, build: &str, out: &Path) -> Result<Stats, String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut command = Command::new(cargo);
    command.args(["run", "-q", "--bin", "osm_walker"]);

    if build == "release" {
        command.arg("--release");
    }

    let _ = std::fs::remove_file(out);
    let status = command
        .current_dir(root)
        .env("OSM_WALKER_BENCH", out)
        .stdout(Stdio::null())
        .status()
        .map_err(|error| error.to_string())?;

    if !status.success() {
        return Err(format!("app exited with {status}"));
    }

    let text = std::fs::read_to_string(out).map_err(|error| error.to_string())?;
    parse(&text).ok_or_else(|| format!("cannot parse {}: {text:?}", PathBuf::from(out).display()))
}

/// Reads bench mode output: `frames N max_tiles M` and `avg A p95 B max C`.
fn parse(text: &str) -> Option<Stats> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let value = |key: &str| -> Option<f64> {
        let at = words.iter().position(|word| *word == key)?;
        words.get(at + 1)?.parse().ok()
    };

    Some(Stats {
        avg: value("avg")?,
        p95: value("p95")?,
        max: value("max")?,
        max_tiles: value("max_tiles")?,
    })
}

/// Median of each metric on its own.
fn median(runs: &[Stats]) -> Stats {
    let of = |metric: fn(&Stats) -> f64| {
        let mut values: Vec<f64> = runs.iter().map(metric).collect();
        values.sort_by(f64::total_cmp);
        let middle = values.len() / 2;

        if values.len() % 2 == 1 {
            values[middle]
        } else {
            (values[middle - 1] + values[middle]) / 2.0
        }
    };

    Stats {
        avg: of(|s| s.avg),
        p95: of(|s| s.p95),
        max: of(|s| s.max),
        max_tiles: of(|s| s.max_tiles),
    }
}

/// Relative change from `before` to `now`: 0.1 is 10% slower.
fn change(now: f64, before: f64) -> f64 {
    (now - before) / before
}

fn regressed_avg(now: &Stats, baseline: &Stats) -> bool {
    change(now.avg, baseline.avg) > MAX_SLOWDOWN
}

fn stats_to_json(stats: &Stats) -> Value {
    let round = |value: f64| (value * 1000.0).round() / 1000.0;
    json!({
        "avg": round(stats.avg),
        "p95": round(stats.p95),
        "max": round(stats.max),
        "max_tiles": stats.max_tiles,
    })
}

fn stats_from_json(value: &Value) -> Option<Stats> {
    Some(Stats {
        avg: value["avg"].as_f64()?,
        p95: value["p95"].as_f64()?,
        max: value["max"].as_f64()?,
        max_tiles: value["max_tiles"].as_f64()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats(avg: f64) -> Stats {
        Stats {
            avg,
            p95: avg * 2.0,
            max: avg * 3.0,
            max_tiles: 20.0,
        }
    }

    #[test]
    fn parses_bench_mode_output() {
        let text = "frames 420 max_tiles 20\navg 0.96 p95 3.38 max 12.46\n";

        assert_eq!(
            parse(text),
            Some(Stats {
                avg: 0.96,
                p95: 3.38,
                max: 12.46,
                max_tiles: 20.0
            })
        );
        // Bench mode adds per-zoom lines and the worst loading frame after the overall ones; the first `avg` wins.
        let with_zooms = format!(
            "{text}z13 avg 0.50 p95 0.60 max 0.70\nz18 avg 9.00 p95 9 max 9\nloading max 30.00 at z16\n"
        );
        assert_eq!(parse(&with_zooms), parse(text));
        assert_eq!(parse("frames 420\navg 0.96"), None);
        assert_eq!(parse("avg x p95 1 max 2 max_tiles 3"), None);
    }

    #[test]
    fn median_takes_each_metric_on_its_own() {
        let runs = [
            Stats {
                avg: 3.0,
                p95: 1.0,
                max: 9.0,
                max_tiles: 20.0,
            },
            Stats {
                avg: 1.0,
                p95: 5.0,
                max: 7.0,
                max_tiles: 20.0,
            },
            Stats {
                avg: 2.0,
                p95: 4.0,
                max: 8.0,
                max_tiles: 21.0,
            },
        ];

        assert_eq!(
            median(&runs),
            Stats {
                avg: 2.0,
                p95: 4.0,
                max: 8.0,
                max_tiles: 20.0
            }
        );
        assert_eq!(median(&runs[..2]).avg, 2.0);
    }

    #[test]
    fn regression_is_an_average_over_ten_percent_worse() {
        let baseline = stats(1.0);

        assert!(!regressed_avg(&stats(1.09), &baseline));
        assert!(!regressed_avg(&stats(0.5), &baseline));
        assert!(regressed_avg(&stats(1.11), &baseline));
    }

    #[test]
    fn baseline_round_trips_through_json() {
        let json = json!({ "release": stats_to_json(&stats(1.25)) });

        assert_eq!(stats_from_json(&json["release"]), Some(stats(1.25)));
        assert_eq!(stats_from_json(&json["debug"]), None);
    }
}
