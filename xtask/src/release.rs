//! `release`: a tag's deliverables, built and checked on this machine (ADR-0006).
//!
//! On a fresh clone of the tag, the tag's own xtask checks that the tag names the workspace's
//! version, runs every check as `ci` does, and, only if all of that passed, builds each server
//! in release mode, zips it as ADR-0003 names it, and writes the checksums. They are copied to
//! `dist/<tag>/`. Publishing them is the owner's: pushing the tag and making the GitHub
//! release.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::ci::{self, Job, Source};
use crate::exec;
use crate::gate;
use crate::steps::Step;
use crate::sums;

/// The device servers a release ships: each the binary of a crate of its own (CLAUDE.md).
const SERVERS: [&str; 1] = ["tetera2-simulator"];

/// The only platform the servers are built for.
const TRIPLE: &str = "x86_64-pc-windows-msvc";

const TAG: &str = "the tag names the workspace's version";
const BUILD: &str = "build: the servers, in release mode";
const PACKAGE: &str = "package: a zip for each server";
const SUMS: &str = "checksums: SHA256SUMS";

/// Builds `tag`'s deliverables on a fresh clone of it, into `dist/<tag>/`.
pub fn run(root: &Path, tag: &str) -> Result<(), String> {
    let tag_ref = format!("refs/tags/{tag}");
    ci::git(root, &["rev-parse", "--verify", "--quiet", &tag_ref]).map_err(|_| {
        format!(
            "`{tag}` isn't a tag of this repository: tag the commit first, with the owner's word"
        )
    })?;
    let job = Job::Release(tag.to_owned());
    let finished = ci::on_clone(root, &tag_ref, &Source::Given(tag.to_owned()), &job)?;
    if finished.failed > 0 {
        return Err(format!(
            "release {tag} failed: {} of {} steps; nothing was copied to dist/",
            finished.failed, finished.steps
        ));
    }

    let from = finished.clone.join("dist");
    let to = root.join("dist").join(tag);
    if to.exists() {
        std::fs::remove_dir_all(&to).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    std::fs::create_dir_all(&to).map_err(|e| format!("{}: {e}", to.display()))?;
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&from).map_err(|e| format!("{}: {e}", from.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_file() {
            let name = path.file_name().ok_or("a file without a name")?;
            std::fs::copy(&path, to.join(name)).map_err(|e| format!("{}: {e}", path.display()))?;
            files.push(name.to_string_lossy().into_owned());
        }
    }
    files.sort();
    let summary = finished.out.join("summary.md");
    println!("==> {tag}'s deliverables, in {}:", to.display());
    for file in &files {
        println!("      {file}");
    }
    println!(
        "==> To publish them, with the owner's word:\n\
         \x20     git push origin {tag}\n\
         \x20     then make the GitHub release of {tag} with these files, and its summary,\n\
         \x20     {}, as its notes",
        summary.display()
    );
    Ok(())
}

/// Inside the clone: every step of the release, recorded in `out` for the xtask that cloned it.
pub fn in_clone(root: &Path, out: &Path, tag: &str) -> Result<(), String> {
    let (tag_root, tag_name) = (root.to_owned(), tag.to_owned());
    let mut steps = vec![Step::check(TAG, move || check_tag(&tag_root, &tag_name))];
    steps.extend(gate::checks(root));
    // A release is built only from a commit that passed everything.
    let mut cargo = Command::new("cargo");
    cargo
        .current_dir(root)
        .args(["build", "--release", "--locked"]);
    for server in SERVERS {
        cargo.args(["--package", server]);
    }
    let mut build = Step::run(BUILD, cargo);
    build.needs = steps.iter().map(|step| step.name.clone()).collect();
    steps.push(build);
    let (package_root, target) = (root.to_owned(), target_dir(root));
    steps.push(Step::check(PACKAGE, move || package(&package_root, &target)).needing(BUILD));
    let dist = root.join("dist");
    steps.push(Step::check(SUMS, move || sums::write(&dist)).needing(PACKAGE));
    ci::record(steps, out)
}

/// The tag must be `v` and the workspace's version: the zips are named for the version.
fn check_tag(root: &Path, tag: &str) -> Result<(), String> {
    let version = workspace_version(root)?;
    if tag == format!("v{version}") {
        Ok(())
    } else {
        Err(format!(
            "the tag {tag} isn't v{version}, the workspace's version (Cargo.toml)"
        ))
    }
}

/// The workspace's version, which every crate takes.
fn workspace_version(root: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(root.join("Cargo.toml")).map_err(|e| e.to_string())?;
    let manifest: toml::Table = toml::from_str(&text).map_err(|e| format!("Cargo.toml: {e}"))?;
    manifest
        .get("workspace")
        .and_then(|w| w.get("package"))
        .and_then(|p| p.get("version"))
        .and_then(|v| v.as_str())
        .map(ToOwned::to_owned)
        .ok_or_else(|| "Cargo.toml has no workspace.package.version".into())
}

/// Cargo's target folder: `target/`, or another that `ci` and `release` name.
fn target_dir(root: &Path) -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("target"))
}

/// A server's release asset, as ADR-0003 names it: `<server>-<version>-<triple>.zip`.
fn zip_name(server: &str, version: &str) -> String {
    format!("{server}-{version}-{TRIPLE}.zip")
}

/// Zips each server's release build into a fresh `dist/`, its `.exe` at the zip's root, where
/// tetera2's `cargo xtask fetch` takes it from.
fn package(root: &Path, target: &Path) -> Result<(), String> {
    let version = workspace_version(root)?;
    let dist = root.join("dist");
    if dist.exists() {
        std::fs::remove_dir_all(&dist).map_err(|e| format!("{}: {e}", dist.display()))?;
    }
    std::fs::create_dir_all(&dist).map_err(|e| format!("{}: {e}", dist.display()))?;
    let release = target.join("release");
    for server in SERVERS {
        let exe = format!("{server}.exe");
        if !release.join(&exe).is_file() {
            return Err(format!("{} wasn't built", release.join(&exe).display()));
        }
        let zip = zip_name(server, &version);
        let output = exec::tar()
            .current_dir(&dist)
            .args(["-a", "-c", "-f", &zip, "-C"])
            .arg(&release)
            .arg(&exe)
            .output()
            .map_err(|e| format!("couldn't start tar: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "tar, making {zip}: {}, {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tetera2-devices-xtask-release-{test}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn workspace(root: &Path, version: &str) {
        let text = format!("[workspace]\n[workspace.package]\nversion = \"{version}\"\n");
        std::fs::write(root.join("Cargo.toml"), text).unwrap();
    }

    #[test]
    fn the_tag_must_name_the_version() {
        let root = folder("tag");
        workspace(&root, "0.3.1");
        assert_eq!(check_tag(&root, "v0.3.1"), Ok(()));
        assert!(
            check_tag(&root, "v0.3.2")
                .unwrap_err()
                .contains("isn't v0.3.1")
        );
        assert!(check_tag(&root, "0.3.1").is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn assets_are_named_as_adr_0003_says() {
        assert_eq!(
            zip_name("tetera2-simulator", "0.1.0"),
            "tetera2-simulator-0.1.0-x86_64-pc-windows-msvc.zip"
        );
    }

    #[test]
    fn each_server_is_zipped_with_its_exe_at_the_root() {
        let root = folder("package");
        workspace(&root, "0.3.1");
        let target = root.join("target");
        let release = target.join("release");
        std::fs::create_dir_all(&release).unwrap();
        std::fs::write(release.join("tetera2-simulator.exe"), b"not a real program").unwrap();
        // What a release before left is gone.
        std::fs::create_dir_all(root.join("dist")).unwrap();
        std::fs::write(root.join("dist").join("old.zip"), b"").unwrap();

        package(&root, &target).unwrap();

        let dist = root.join("dist");
        let zip = "tetera2-simulator-0.3.1-x86_64-pc-windows-msvc.zip";
        let names: Vec<String> = std::fs::read_dir(&dist)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, [zip]);
        let listing = exec::tar().arg("-tf").arg(dist.join(zip)).output().unwrap();
        assert!(listing.status.success(), "{listing:?}");
        assert_eq!(
            String::from_utf8_lossy(&listing.stdout).trim(),
            "tetera2-simulator.exe"
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_server_that_wasnt_built_is_refused() {
        let root = folder("unbuilt");
        workspace(&root, "0.3.1");
        let why = package(&root, &root.join("target")).unwrap_err();
        assert!(why.contains("wasn't built"), "{why}");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
