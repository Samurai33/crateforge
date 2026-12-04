//! PERF-01 harness: synthetic library generator + checks of the PRD §5 budgets (docs/TESTING.md 4).
//! A developer tool: it prints its report, so the `print_*` lints are allowed here.
#![forbid(unsafe_code)]
#![allow(clippy::print_stdout, clippy::print_stderr)]
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]

mod run;
mod synth;

use std::{error::Error, path::PathBuf, process::ExitCode};

pub(crate) type Res<T> = Result<T, Box<dyn Error>>;

const USAGE: &str = "usage: cf-bench gen <N> [--dir D] [--files M] | \
run [--n N] [--dir D] [--files M] [--json out.json] [--baseline b.json] [--pages-only]";

fn main() -> ExitCode {
    match real_main() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn real_main() -> Res<bool> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = flag(&args, "--dir")
        .map_or_else(|| std::env::temp_dir().join("cf-bench-data"), PathBuf::from);
    let files = flag(&args, "--files")
        .map(|v| v.parse::<usize>())
        .transpose()?;
    match args.first().map(String::as_str) {
        Some("gen") => {
            let n: usize = args.get(1).ok_or(USAGE)?.parse()?;
            std::fs::create_dir_all(&dir)?;
            synth::library(&dir, n)?;
            if let Some(m) = files {
                synth::audio_files(&dir, m)?;
            }
            Ok(true)
        }
        Some("run") => {
            let n = flag(&args, "--n").map_or(Ok(100_000), |v| v.parse())?;
            let json = flag(&args, "--json").map(PathBuf::from);
            let baseline = flag(&args, "--baseline").map(PathBuf::from);
            std::fs::create_dir_all(&dir)?;
            run::run(
                &dir,
                n,
                files.unwrap_or(5_000),
                json,
                baseline.as_deref(),
                args.iter().any(|a| a == "--pages-only"),
            )
        }
        _ => Err(USAGE.into()),
    }
}
