//! What is worth running before a push. CI compares the same fingerprints and runs the same Clippy.
use crate::advisory;
use anyhow::{Result, bail, ensure};
use std::{path::Path, process::Command};

pub fn main(args: &[String]) -> Result<()> {
    let root = Path::new(".");
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["vendor"] => advisory::check_vendored(root),
        [] => {
            let vendor = advisory::check_vendored(root);
            let clippy = Command::new("cargo")
                .args(["clippy", "--locked", "--workspace", "--all-targets", "--", "-D", "warnings"])
                .status()?;
            vendor?;
            ensure!(clippy.success(), "Clippy found something");
            println!("Ready to push. CI also tests the systems this computer cannot build for.");
            Ok(())
        }
        _ => bail!("usage: cargo xtask check [vendor]"),
    }
}
