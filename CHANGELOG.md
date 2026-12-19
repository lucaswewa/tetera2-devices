# Changelog

All notable changes to `tetera2-devices` are recorded here, in the format of [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.0] - 2026-12-18

The first release: the simulator, a stage and a camera served as teta-wot Things, which starts the way tetera2 starts the core, for tetera2's development and end-to-end tests. Its asset is `tetera2-simulator-0.1.0-x86_64-pc-windows-msvc.zip`, holding `tetera2-simulator.exe`, with `SHA256SUMS` ([ADR-0003](https://github.com/lucaswewa/tetera2/blob/main/docs/adr/0003-repositories-pins-and-deliverables.md)). It runs on Windows 11 on x86_64 only.

### Added

- **Starting like the core** ([ADR-0004](https://github.com/lucaswewa/tetera2/blob/main/docs/adr/0004-the-desktop-shell-and-the-core-sidecar.md)), in `tetera2-device`, which every device server uses.
  - **`--managed`,** as tetera2 starts it:
    - it serves on 127.0.0.1, on a port it picks;
    - it writes a fresh 256-bit token to `%LOCALAPPDATA%\tetera2\tokens\<server>-<pid>.token`, or to `--token-dir <folder>`;
    - once it accepts connections, it writes one line on stdout: `{"ready": true, "version", "port", "pid", "token"}`;
    - it stops when its stdin closes, or on Ctrl-C, and removes its token file.
  - **`--listen <address>`** serves there until Ctrl-C, and says where on stderr.
  - **Exit codes:** 2 for a mistake on the command line, 1 when serving fails.
- **The stage,** `stage`:
  - **Properties:** `position`, `moving`, `limits` (x ±50 mm, y ±37.5 mm, z ±5 mm, in micrometres) and `speed`.
  - **Actions:** `move_to`, `home` and `halt`.
  - **How it moves:** a move takes the time a stage would, updating `position` every 20 ms.
    - It ends where the stage is when its invocation is cancelled, when `halt` is invoked, or when another move starts.
    - A position past the limits is refused before the stage moves.
  - **`halt`, not `stop`:** teta-wot 0.2.0 can't make an action named `stop`.
- **The camera,** `camera`:
  - **Properties:** `sensor` (640 × 480, 16 bits), `exposure`, `gain`, `roi`, `seed` and `frames`.
  - **`snap`:** exposes, then returns the region of interest as a 16-bit greyscale PNG.
  - **Its frames:** a fixed field of beads, with shot and read noise from the seed.
    - The n-th frame after `seed` is set is the same on every run.
    - A region is the same pixels as that part of the full frame.
  - **A region off the sensor,** or an empty one, is refused with `422`.
- **Local CI and releases** ([ADR-0006](https://github.com/lucaswewa/tetera2/blob/main/docs/adr/0006-local-ci-and-releases.md)), adapted from tetera2's:
  - **`cargo xtask gate`** runs the checks on the working tree: nothing from a local checkout in `Cargo.lock`, formatting, clippy, the tests, cargo-deny.
  - **`cargo xtask ci`** runs them on a fresh clone of a commit, and writes a summary.
  - **`cargo xtask release v<version>`** runs them on a fresh clone of a tag, then builds each server's zip and `SHA256SUMS` into `dist/`.

### Known limits

- **Clients don't present the token yet.** Any local process can call the simulator.
- **The token file's permissions** are inherited from `%LOCALAPPDATA%`, not set to the account alone, as ADR-0004 asks.
- **The camera and the stage are independent:** moving the stage doesn't move the image.

[Unreleased]: https://github.com/lucaswewa/tetera2-devices/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/lucaswewa/tetera2-devices/releases/tag/v0.1.0
