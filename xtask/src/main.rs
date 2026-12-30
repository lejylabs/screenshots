//! Release tooling, run as `cargo xtask <command>`.
mod advisory;
#[cfg(windows)]
mod bench;
mod check;
#[cfg(windows)]
mod measure_idle;
#[cfg(target_os = "linux")]
mod native_tests;
mod package;
mod package_app;
#[cfg(windows)]
mod release;
mod run;
mod sign;

const USAGE: &str = "usage: cargo xtask <command>
  check [vendor]  (before a push: Clippy and the fingerprints of the vendored sources, or only those)
  package --target <triple> [--binary <path> --installer <path>] [--output <dir>]
  package-app --package <archive> --output <dir> [--sign-profile <json>] [--notary-profile <name>]
  package-smoke <archive>
  vendored-advisory-view prepare --metadata .. --selected .. --provenance .. --root .. --policy .. --advisory-db-root .. --output ..
  vendored-advisory-view verify-selection <before> <after>
  measure-idle [--seconds <10..600>] [--mode normal|empty|headless|resident|resident-after-ui]  (Windows)
  bench [--save]  (Windows, capture timings against config/performance-baseline.json)
  update-key  (Windows, once: creates the update signing key)
  update-release [--binary <shotlet.exe>]  (Windows, signs the files for a GitHub release;
                 expects shotlet-setup.exe beside the program)
  windows-setup [--binary <shotlet.exe>]  (Windows, writes shotlet-setup.exe beside the program)
  windows-store [--binary <shotlet.exe>]  (Windows, writes the package for the Microsoft Store beside it)
  native-tests uploads|x11  (Linux, private keyring or X server)";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("check") => check::main(&args[1..]),
        Some("package") => package::main(&args[1..]),
        Some("package-app") => package_app::main(&args[1..]),
        Some("package-smoke") => package::smoke_main(&args[1..]),
        Some("vendored-advisory-view") => advisory::main(&args[1..]),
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
        #[cfg(windows)]
        Some("windows-store") => release::store_main(&args[1..]),
        #[cfg(target_os = "linux")]
        Some("native-tests") => native_tests::main(&args[1..]),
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
