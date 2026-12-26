//! Update releases: one signing key, kept outside Git, and the signed files for a GitHub release.
//! Nothing here publishes anything.
use anyhow::{Context, Result, bail, ensure};
use aws_lc_rs::{
    digest,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

const PRIVATE_KEY: &str = "release-keys/update-private.pk8";
const PUBLIC_KEY: &str = "config/update-public-key.txt";
const TARGET: &str = "x86_64-pc-windows-msvc";
const PROGRAM: &str = "screenshots-windows-x64.exe";
const SETUP: &str = "screenshots-windows-x64-setup.exe";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_owned()
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Creates the key pair once. Replacing it would cut off every installed copy from updates.
pub fn key_main(args: &[String]) -> Result<()> {
    ensure!(args.is_empty(), "usage: cargo xtask update-key");
    let private = root().join(PRIVATE_KEY);
    ensure!(!private.exists(), "{PRIVATE_KEY} already exists; it must never be replaced");
    let ignored = Command::new("git")
        .current_dir(root())
        .args(["check-ignore", "--quiet", PRIVATE_KEY])
        .status()?;
    ensure!(ignored.success(), "{PRIVATE_KEY} is not ignored by Git");
    let key = Ed25519KeyPair::generate().context("Could not create a key")?;
    fs::create_dir_all(private.parent().unwrap())?;
    let document = key.to_pkcs8().context("Could not encode the key")?;
    let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&private)?;
    file.write_all(document.as_ref())?;
    file.sync_all()?;
    fs::write(root().join(PUBLIC_KEY), hex(key.public_key().as_ref()) + "\n")?;
    println!("Created {PRIVATE_KEY} and {PUBLIC_KEY}.");
    println!("Back up the private key somewhere safe: without it, installed copies can never be updated again.");
    Ok(())
}

/// The program to release, after checking that it is the version of this source tree.
fn program(args: &[String]) -> Result<PathBuf> {
    let binary = match args {
        [] => root().join("target/release/screenshots.exe"),
        [flag, path] if flag == "--binary" => std::path::absolute(path)?,
        _ => bail!("expected only [--binary <screenshots.exe>]"),
    };
    let version = app_core::version();
    let reported = Command::new(&binary)
        .arg("--version")
        .output()
        .context("Build first: cargo build --locked --release -p screenshots")?;
    ensure!(
        String::from_utf8_lossy(&reported.stdout).trim() == format!("screenshots {version}"),
        "The program is not version {version}; build it again"
    );
    Ok(binary)
}

fn compiler() -> Result<PathBuf> {
    ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"]
        .into_iter()
        .filter_map(std::env::var_os)
        .flat_map(|folder| ["Inno Setup 6", "Programs/Inno Setup 6"].map(|name| Path::new(&folder).join(name).join("ISCC.exe")))
        .find(|path| path.is_file())
        .context("Install Inno Setup 6 first: https://jrsoftware.org/isdl.php")
}

/// Wraps the finished program into the setup, without changing it.
pub fn setup_main(args: &[String]) -> Result<()> {
    let binary = program(args)?;
    let status = Command::new(compiler()?)
        .arg("/Qp")
        .arg(format!("/DVersion={}", app_core::version()))
        .arg(format!("/DProgram={}", binary.display()))
        .arg(format!("/O{}", binary.parent().context("Invalid program path")?.display()))
        .arg(root().join("packaging/windows/setup.iss"))
        .status()?;
    ensure!(status.success(), "Inno Setup failed");
    println!("Created {}", binary.with_file_name("screenshots-setup.exe").display());
    Ok(())
}

pub fn main(args: &[String]) -> Result<()> {
    let binary = program(args)?;
    let version = app_core::version();
    let setup = fs::read(binary.with_file_name("screenshots-setup.exe")).context("No setup beside the program; run cargo xtask windows-setup")?;
    ensure!(is_setup_of(&setup, version), "The setup is not version {version}; run cargo xtask windows-setup again");
    let output = root().join(format!("target/update-release/v{version}"));
    write_release(&binary, &output, version, &fs::read(root().join(PRIVATE_KEY)).context("No signing key; see docs/releasing.md")?, &fs::read_to_string(root().join(PUBLIC_KEY))?)?;
    fs::write(output.join(SETUP), setup)?;
    let preview = if version.contains('-') { " --prerelease" } else { "" };
    println!("Signed files are in {}", output.display());
    println!("Publish them with:\n  gh release create v{version} --title \"v{version}\"{preview} --notes-file <notes.md> {}\\*", output.display());
    Ok(())
}

/// Looks for the description that setup.iss puts into the version resource.
fn is_setup_of(setup: &[u8], version: &str) -> bool {
    let text: Vec<u8> = format!("Screenshots {version} Setup").encode_utf16().flat_map(u16::to_le_bytes).collect();
    setup.windows(text.len()).any(|part| part == text)
}

fn write_release(binary: &Path, output: &Path, version: &str, private: &[u8], public: &str) -> Result<()> {
    let key = Ed25519KeyPair::from_pkcs8(private).map_err(|_| anyhow::anyhow!("Unreadable signing key"))?;
    let program = fs::read(binary)?;
    let manifest = app_core::ReleaseManifest {
        format: 1,
        version: version.into(),
        artifacts: vec![app_core::ReleaseArtifact {
            target: TARGET.into(),
            file: PROGRAM.into(),
            size: program.len() as u64,
            sha256: hex(digest::digest(&digest::SHA256, &program).as_ref()),
        }],
    };
    let manifest = serde_json::to_vec_pretty(&manifest)?;
    let signature = key.sign(&manifest);
    // Exactly what installed copies do, with the key that is compiled into them.
    app_core::ReleaseManifest::verified(&manifest, signature.as_ref(), public)
        .context("The signing key does not belong to the key in the app")?;
    fs::create_dir_all(output.parent().context("Invalid output folder")?)?;
    fs::create_dir(output).with_context(|| format!("{} already exists", output.display()))?;
    fs::write(output.join(PROGRAM), &program)?;
    fs::write(output.join("release.json"), &manifest)?;
    fs::write(output.join("release.json.sig"), signature.as_ref())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn releases_are_signed_for_the_key_in_the_app_only() -> Result<()> {
        let folder = std::env::temp_dir().join(format!("screenshots-release-{}", std::process::id()));
        fs::create_dir_all(&folder)?;
        let binary = folder.join("input.exe");
        fs::write(&binary, "program")?;
        let key = Ed25519KeyPair::generate()?;
        let (private, public) = (key.to_pkcs8()?, hex(key.public_key().as_ref()));
        let other = hex(Ed25519KeyPair::generate()?.public_key().as_ref());
        let output = folder.join("v1");
        assert!(write_release(&binary, &output, "0.1.0", private.as_ref(), &other).is_err());
        assert!(!output.exists());
        write_release(&binary, &output, "0.1.0", private.as_ref(), &public)?;
        let manifest = app_core::ReleaseManifest::verified(
            &fs::read(output.join("release.json"))?,
            &fs::read(output.join("release.json.sig"))?,
            &public,
        )?;
        assert_eq!((manifest.version.as_str(), manifest.artifacts[0].size), ("0.1.0", 7));
        assert!(write_release(&binary, &output, "0.1.0", private.as_ref(), &public).is_err());
        fs::remove_dir_all(folder)?;
        Ok(())
    }
}
