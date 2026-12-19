//! The simulator's binary, started as tetera2's xtask and end-to-end tests will start it.

use std::process::{Command, Output};

/// Runs the binary Cargo built for these tests, to its end.
fn simulator(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tetera2-simulator"))
        .args(args)
        .output()
        .expect("the simulator starts")
}

#[test]
fn prints_the_crates_version() {
    let out = simulator(&["--version"]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        concat!("tetera2-simulator ", env!("CARGO_PKG_VERSION"), "\n")
    );
    assert!(out.stderr.is_empty(), "{out:?}");
}

#[test]
fn refuses_an_unknown_argument_with_the_usage() {
    let out = simulator(&["--no-such-flag"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.starts_with("tetera2-simulator: unknown argument `--no-such-flag`"),
        "{stderr}"
    );
    assert!(stderr.contains("Usage: tetera2-simulator"), "{stderr}");
}
