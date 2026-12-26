//! Being an integration test, this also makes `cargo test --workspace` build the xtask binary
//! that CI runs next, with the features that build already used.
use std::process::Command;

#[test]
fn unknown_commands_print_the_usage_and_fail() {
    for arguments in [&[][..], &["unknown"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_xtask")).args(arguments).output().unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).starts_with("usage: cargo xtask"));
    }
}
