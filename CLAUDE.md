# Working on tetera2-devices

`tetera2-devices` holds [tetera2](https://github.com/lucaswewa/tetera2)'s device servers. Each is a teta-wot server of Things in a process of its own, so a vendor's SDK that crashes doesn't take the core down. It publishes each server's binary ([ADR-0003](https://github.com/lucaswewa/tetera2/blob/main/docs/adr/0003-repositories-pins-and-deliverables.md)), and depends on teta-wot and tetera2-protocol.

- **The architecture** is tetera2's [`docs/architecture.md`](https://github.com/lucaswewa/tetera2/blob/main/docs/architecture.md), and its decisions are tetera2's [`docs/adr/`](https://github.com/lucaswewa/tetera2/blob/main/docs/adr/README.md). An ADR named here is tetera2's.
- **The plan,** this repository's phases, is tetera2's [`docs/plan/tetera2-devices.md`](https://github.com/lucaswewa/tetera2/blob/main/docs/plan/tetera2-devices.md), until this repository has docs of its own.
- **A decision that changes the architecture** gets an ADR first, in tetera2, in its template's format, with the status "Proposed" until the owner accepts it.

## Delivering a change

- **One branch and one pull request per change.** The owner approves every pull request before it is merged.
  - Never merge without that approval.
  - Never push to `main`, and never create a tag, without the owner's word.
  - **A phase of the plan** is one such change: the branch `d1.2-short-name`, the title `D1.2: <title>`, its description as [how phases work](https://github.com/lucaswewa/tetera2/blob/main/docs/plan/README.md#how-phases-work) says.
- **A change across repositories lands bottom-up:** the protocol first, then this repository, then tetera2's pins.
- **Nothing from a local checkout is committed:** no `[patch]` to a path in `Cargo.lock`. Two repositories are worked on at once through the `[patch]` table in `C:\repos\.cargo\config.toml` ([ADR-0003](https://github.com/lucaswewa/tetera2/blob/main/docs/adr/0003-repositories-pins-and-deliverables.md), decision 9), which is never committed.

## Rules

- **Platforms.** Windows 11 on x86_64 only.
- **CI and releases run on the owner's machine,** not on GitHub ([ADR-0006](https://github.com/lucaswewa/tetera2/blob/main/docs/adr/0006-local-ci-and-releases.md)). GitHub runs no workflow; don't add one.
- **Line endings.** The repository stores LF.
- **Unsafe code** is forbidden in the workspace (`unsafe_code = "forbid"`). A vendor's SDK reached through FFI needs it: that is the owner's decision, for the one crate that needs it.
- **The devices:**
  - **each server is a binary of its own,** so that no two vendors' SDKs share a process;
  - **a vendor's SDK** sits behind a feature of its own server, out of the default build;
  - **an emergency stop is hardware's,** never this software's ([ADR-0002](https://github.com/lucaswewa/tetera2/blob/main/docs/adr/0002-the-control-and-data-planes.md), decision 1).
- **Tests:**
  - wait for a condition, never a fixed time;
  - give each test its own folder and port: port 0, or a temporary directory.

## Dependencies

- **Licences** must be on deny.toml's list: MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, Unicode-3.0, CC0-1.0 or Unlicense. Anything else, MPL-2.0 and a vendor's proprietary SDK included, needs the owner's decision, recorded under `exceptions` in deny.toml for the one crate that needs it.
- **Use versions at least two weeks old.**
  - Cargo: `cargo update -p <crate> --precise <version>` back to the newest version old enough, for each crate that is newer.
  - An advisory that only a newer version fixes goes to the owner: wait, or take the newer version.
- **teta-wot and tetera2-protocol** are git dependencies on a release's tag, never on a branch or a path.
- **Name each new dependency** in the pull request, with what it is for.

## Checks

[ADR-0006](https://github.com/lucaswewa/tetera2/blob/main/docs/adr/0006-local-ci-and-releases.md). The two commands run the same checks: nothing from a local checkout in `Cargo.lock`, formatting, clippy, the tests and cargo-deny.

- **Before each commit,** on the working tree; it stops at the first failure:

  ```powershell
  cargo xtask gate
  ```

- **Before opening a pull request, and again on its last commit,** on a fresh clone of the commit:

  ```powershell
  cargo xtask ci
  ```

  It checks the commit, not the working tree, so commit first. Paste its `summary.md`, from `target/ci/runs/`, into the pull request's description. A pull request is merged only with a passing summary for its head commit.

## Releases

[ADR-0006](https://github.com/lucaswewa/tetera2/blob/main/docs/adr/0006-local-ci-and-releases.md). Only with the owner's word, at each step:

1. The owner tags the commit `v<version>`, the workspace's version in `Cargo.toml`.
2. Build and check the release on a fresh clone of the tag:

   ```powershell
   cargo xtask release v0.1.0
   ```

   Its deliverables go to `dist/v0.1.0/`, and its summary to `target/ci/runs/`. They are the assets [ADR-0003](https://github.com/lucaswewa/tetera2/blob/main/docs/adr/0003-repositories-pins-and-deliverables.md) names: `tetera2-simulator-<version>-x86_64-pc-windows-msvc.zip`, holding `tetera2-simulator.exe`, and `SHA256SUMS`.
3. The owner pushes the tag and makes the GitHub release from those files, with the summary as its notes.
