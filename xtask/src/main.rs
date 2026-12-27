//! Release tooling, run as `cargo xtask <command>`.
mod advisory;
#[cfg(windows)]
mod bench;
mod ci;
#[cfg(windows)]
mod measure_idle;
#[cfg(target_os = "linux")]
mod native_tests;
mod package;
mod package_app;
mod policy_controls;
#[cfg(windows)]
mod release;
mod run;
mod sign;

const USAGE: &str = "usage: cargo xtask <command>
  package --target <triple> [--binary <path> --installer <path>] [--output <dir>]
  package-app --package <archive> --output <dir> [--sign-profile <json>] [--notary-profile <name>]
  package-smoke <archive>
  vendored-advisory-view prepare --metadata .. --selected .. --provenance .. --root .. --policy .. --advisory-db-root .. --output ..
  vendored-advisory-view verify-selection <before> <after>
  dependency-policy-controls --tool .. --evidence .. --policy .. --advisory-db-root ..
  measure-idle [--seconds <10..600>] [--mode normal|empty|headless|resident|resident-after-ui]  (Windows)
  bench [--save]  (Windows, capture timings against config/performance-baseline.json)
  update-key  (Windows, once: creates the update signing key)
  update-release [--binary <screenshots.exe>]  (Windows, signs the files for a GitHub release;
                 expects screenshots-setup.exe beside the program)
  windows-setup [--binary <screenshots.exe>]  (Windows, writes screenshots-setup.exe beside the program)
  native-tests uploads|x11  (Linux, private keyring or X server)";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("package") => package::main(&args[1..]),
        Some("package-app") => package_app::main(&args[1..]),
        Some("package-smoke") => package::smoke_main(&args[1..]),
        Some("vendored-advisory-view") => advisory::main(&args[1..]),
        Some("dependency-policy-controls") => policy_controls::main(&args[1..]),
        #[cfg(windows)]
        Some("bench") => bench::main(&args[1..]),
        #[cfg(windows)]
        Some("measure-idle") => measure_idle::main(&args[1..]),
        #[cfg(windows)]
        Some("update-key") => release::key_main(&args[1..]),
        #[cfg(windows)]
        Some("update-release") => release::main(&args[1..]),
        #[cfg(windows)]
        Some("windows-setup") => release::setup_main(&args[1..]),
        #[cfg(target_os = "linux")]
        Some("native-tests") => native_tests::main(&args[1..]),
        Some("ci") => ci::main(&args[1..]),
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };
    if let Err(error) = result {
        eprintln!("error: {error:#}");
        std::process::exit(1);
    }
}
