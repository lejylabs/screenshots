//! `cargo xtask bench`: capture timings of the optimized program against `config/performance-baseline.json`.
//! It opens no window and injects no input; the screen is read into memory and discarded.
//! Numbers only compare runs on one computer, so CI does not run it.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Map, Value};
use std::{fs, path::Path, process::Command};

const BASELINE: &str = "config/performance-baseline.json";
/// Medians vary by a few percent between runs; more than this is a regression.
const SLOWER: f64 = 1.25;
const TEST: &str = "capture_worker::tests::windows_capture_latency";

fn regressions(baseline: &Value, current: &Value) -> Result<Vec<String>> {
    for size in ["width", "height"] {
        ensure!(baseline[size] == current[size], "The baseline belongs to another screen size; use --save");
    }
    let mut slower = Vec::new();
    for (name, value) in current.as_object().context("Benchmark report")? {
        let Some(now) = value["p50_ms"].as_f64() else { continue };
        let before = baseline[name]["p50_ms"].as_f64();
        println!(
            "{name:<18} p50 {now:>6.1} ms   p95 {:>6.1} ms   baseline p50 {}",
            value["p95_ms"].as_f64().unwrap_or_default(),
            before.map_or("-".into(), |before| format!("{before:.1} ms ({:+.0} %)", (now / before - 1.0) * 100.0)),
        );
        if before.is_some_and(|before| now > before * SLOWER) {
            slower.push(name.clone());
        }
    }
    Ok(slower)
}

fn cargo(args: &[&str], binary: &Path) -> Result<String> {
    let output = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args(args)
        .env("SCREENSHOTS_NATIVE_BENCH_BINARY", binary)
        .stderr(std::process::Stdio::inherit())
        .output()?;
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    ensure!(output.status.success(), "cargo {} failed\n{text}", args.join(" "));
    Ok(text)
}

pub fn main(args: &[String]) -> Result<()> {
    let save = match args {
        [] => false,
        [flag] if flag == "--save" => true,
        _ => bail!("usage: cargo xtask bench [--save]"),
    };
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).parent().context("Workspace is missing")?;
    let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| workspace.join("target"), Into::into);
    let binary = target.join("release-fast/screenshots.exe");
    let profile = ["--locked", "--profile", "release-fast", "-p", "screenshots"];
    cargo(&[&["build"], &profile[..]].concat(), &binary)?;
    let test = ["--bin", "screenshots", TEST, "--", "--exact", "--ignored", "--nocapture"];
    let output = cargo(&[&["test"], &profile[..], &test].concat(), &binary)?;
    let report = output.lines().find(|line| line.starts_with('{')).context("The benchmark printed no report")?;
    let current: Value = serde_json::from_str(report)?;
    let path = workspace.join(BASELINE);
    if save {
        // Sorted keys keep the committed file stable.
        let sorted: std::collections::BTreeMap<_, _> =
            serde_json::from_value::<Map<String, Value>>(current)?.into_iter().collect();
        fs::write(&path, serde_json::to_string_pretty(&sorted)? + "\n")?;
        println!("Wrote {BASELINE}");
        return Ok(());
    }
    let baseline = serde_json::from_slice(&fs::read(&path).with_context(|| format!("{BASELINE}; use --save once"))?)?;
    let slower = regressions(&baseline, &current)?;
    ensure!(slower.is_empty(), "More than 25 % slower than {BASELINE}: {}. Repeat on an idle computer.", slower.join(", "));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_clear_slowdowns_on_the_same_screen_fail() {
        let run = |ms: f64, width: u32| json!({"width": width, "height": 1, "capture": {"p50_ms": ms, "p95_ms": ms}});
        assert!(regressions(&run(100.0, 1), &run(124.0, 1)).unwrap().is_empty());
        assert_eq!(regressions(&run(100.0, 1), &run(126.0, 1)).unwrap(), ["capture"]);
        assert!(regressions(&run(100.0, 1), &run(100.0, 2)).is_err());
    }
}
