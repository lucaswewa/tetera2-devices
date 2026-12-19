//! The gate: every check, in the order a failure is cheapest to find (ADR-0006). `cargo xtask
//! gate` runs it on the working tree; `cargo xtask ci` runs it on a fresh clone of a commit.

use std::path::Path;
use std::process::Command;

use crate::steps::{self, Step};

/// The gate's steps for the repository at `root`.
pub fn checks(root: &Path) -> Vec<Step> {
    let cargo = |args: &[&str]| {
        let mut command = Command::new("cargo");
        command.current_dir(root).args(args);
        command
    };
    let lock_root = root.to_owned();
    vec![
        Step::check("Cargo.lock: nothing from a local checkout", move || {
            check_lockfile(&lock_root)
        }),
        Step::run("cargo fmt", cargo(&["fmt", "--all", "--check"])),
        Step::run(
            "cargo clippy",
            cargo(&[
                "clippy",
                "--workspace",
                "--all-targets",
                "--locked",
                "--",
                "-D",
                "warnings",
            ]),
        ),
        Step::run("cargo test", cargo(&["test", "--workspace", "--locked"])),
        // Errors only, as in tetera2: a duplicate version is a warning, not a failure.
        Step::run(
            "cargo deny: licences, advisories, sources",
            cargo(&["deny", "--locked", "--log-level", "error", "check"]),
        ),
    ]
}

/// Runs the gate on the working tree, stopping at the first failure.
pub fn run(root: &Path) -> Result<(), String> {
    steps::on_terminal(checks(root))?;
    println!("==> the gate passed");
    Ok(())
}

/// Refuses a `Cargo.lock` that points outside the repository: a `[patch]` left from working on
/// two repositories at once (ADR-0003).
fn check_lockfile(root: &Path) -> Result<(), String> {
    let lock =
        std::fs::read_to_string(root.join("Cargo.lock")).map_err(|e| format!("Cargo.lock: {e}"))?;
    let local = local_packages(&lock, &members(root)?);
    if local.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Cargo.lock has packages from a local folder, through a [patch]: {}",
            local.join(", ")
        ))
    }
}

/// The workspace's own packages, as `Cargo.toml`'s `members` names them: each crate in
/// `crates/`, and `xtask`.
fn members(root: &Path) -> Result<Vec<String>, String> {
    let crates = root.join("crates");
    let mut manifests = vec![root.join("xtask").join("Cargo.toml")];
    for entry in std::fs::read_dir(&crates).map_err(|e| format!("{}: {e}", crates.display()))? {
        let manifest = entry.map_err(|e| e.to_string())?.path().join("Cargo.toml");
        if manifest.is_file() {
            manifests.push(manifest);
        }
    }
    manifests.iter().map(|path| package_name(path)).collect()
}

/// The `package.name` of a crate's manifest.
fn package_name(manifest: &Path) -> Result<String, String> {
    let at = |e: &dyn std::fmt::Display| format!("{}: {e}", manifest.display());
    let text = std::fs::read_to_string(manifest).map_err(|e| at(&e))?;
    let table: toml::Table = toml::from_str(&text).map_err(|e| at(&e))?;
    table
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str())
        .map(ToOwned::to_owned)
        .ok_or_else(|| at(&"no package.name"))
}

/// The packages of a `Cargo.lock` without a source that aren't the workspace's own.
fn local_packages(lock: &str, members: &[String]) -> Vec<String> {
    lock.split("[[package]]")
        .skip(1)
        .filter(|package| {
            !package
                .lines()
                .any(|l| l.trim_start().starts_with("source = "))
        })
        .filter_map(|package| {
            package
                .lines()
                .find_map(|l| l.trim_start().strip_prefix("name = "))
                .map(|name| name.trim_matches('"').to_owned())
        })
        .filter(|name| !members.contains(name))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_from_a_patch_are_found() {
        let lock = r#"
[[package]]
name = "sha2"
version = "0.11.3"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "xtask"
version = "0.1.0"

[[package]]
name = "tetera2-protocol"
version = "0.1.0"
"#;
        let members = vec!["xtask".to_owned(), "tetera2-simulator".to_owned()];
        assert_eq!(
            local_packages(lock, &members),
            vec!["tetera2-protocol".to_owned()]
        );
    }

    #[test]
    fn the_members_are_the_crates_and_xtask() {
        let root = std::env::temp_dir().join(format!(
            "tetera2-devices-xtask-members-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let manifest = |dir: &Path, name: &str| {
            std::fs::create_dir_all(dir).unwrap();
            let text = format!("[package]\nname = \"{name}\"\n");
            std::fs::write(dir.join("Cargo.toml"), text).unwrap();
        };
        manifest(&root.join("xtask"), "xtask");
        manifest(&root.join("crates").join("simulator"), "tetera2-simulator");
        // A folder in crates/ without a manifest isn't a member.
        std::fs::create_dir_all(root.join("crates").join("notes")).unwrap();
        let mut members = members(&root).unwrap();
        members.sort();
        assert_eq!(members, ["tetera2-simulator", "xtask"]);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
