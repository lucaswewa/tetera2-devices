# tetera2-devices

The device servers of [tetera2](https://github.com/lucaswewa/tetera2): each a [teta-wot](https://github.com/lucaswewa/teta-wot) server of Things in a process of its own, so a vendor's SDK that crashes doesn't take the core down. The core is a client of their Things. tetera2 pins their releases, and its end-to-end tests run the simulator beside the core ([ADR-0003](https://github.com/lucaswewa/tetera2/blob/main/docs/adr/0003-repositories-pins-and-deliverables.md)).

## What's here

```
crates/tetera2-simulator/  a simulated camera and stage, for development and the end-to-end tests
crates/tetera2-device/     what the servers share: their command line, how they start and stop
xtask/                     the gate, local CI and releases, adapted from tetera2's
deny.toml                  the licences, advisories and sources allowed: tetera2's list
CLAUDE.md                  how a change is made and checked here
```

The architecture, its decisions and this repository's plan are tetera2's: [`docs/architecture.md`](https://github.com/lucaswewa/tetera2/blob/main/docs/architecture.md), [`docs/adr/`](https://github.com/lucaswewa/tetera2/blob/main/docs/adr/README.md) and [`docs/plan/tetera2-devices.md`](https://github.com/lucaswewa/tetera2/blob/main/docs/plan/tetera2-devices.md).

Every server starts the way the core does ([ADR-0004](https://github.com/lucaswewa/tetera2/blob/main/docs/adr/0004-the-desktop-shell-and-the-core-sidecar.md)), through `tetera2-device`. With `--managed`, it serves on 127.0.0.1 on a port of its own, writes a token file and then one ready line on stdout, and stops when its stdin closes. With `--listen <address>`, it serves on that address until Ctrl-C. Later come a server for each vendor's device, `tetera2-camera-<vendor>` or `tetera2-stage-<vendor>`, with its SDK behind a feature of its own.

## Setting up

Windows 11 on x86_64 only (CLAUDE.md). Cloned beside tetera2's other repositories, under `C:\repos\` (ADR-0003, decision 9).

1. **Visual Studio 2022's C++ build tools**, with the Windows SDK: Rust's MSVC toolchain links with them.
2. **Rust through rustup, on the MSVC host.** The repository pins tetera2's toolchain, 1.98.1 (`rust-toolchain.toml`), but a toolchain file can't name a host, so rustup's default host decides it:

   ```powershell
   rustup set default-host x86_64-pc-windows-msvc
   ```

3. **cargo-deny,** which the checks run:

   ```powershell
   cargo install cargo-deny --version 0.20.2 --locked
   ```

## Working on it

| | |
|---|---|
| `cargo run -p tetera2-simulator -- --managed` | the simulator, as tetera2 starts it: its ready line on stdout. Ctrl+Z and Enter close stdin, and it stops |
| `cargo run -p tetera2-simulator -- --listen 127.0.0.1:8401` | the simulator on a port of your choice, with teta-wot's docs page at <http://127.0.0.1:8401/docs>, until Ctrl-C |
| `cargo xtask gate` | every check, on the working tree: `Cargo.lock` holds nothing from a local checkout, formatting, clippy, the tests, cargo-deny. Run it before each commit |
| `cargo xtask ci` | CI, on this machine ([ADR-0006](https://github.com/lucaswewa/tetera2/blob/main/docs/adr/0006-local-ci-and-releases.md)): every check, on a fresh clone of the last commit. Its summary, in `target/ci/runs/`, goes in the pull request |
| `cargo xtask release v0.1.0` | a release, on this machine: `ci`'s checks on a fresh clone of the tag, then each server's zip and `SHA256SUMS`, into `dist/v0.1.0/`, for the owner to publish |

## The simulator

| Thing | Properties | Actions |
|---|---|---|
| `stage` | `position`, `moving`, `limits` (x ±50 mm, y ±37.5 mm, z ±5 mm), `speed` | `move_to`, `home`, `halt`. A move takes the time a stage would, updating `position` as it goes; it ends where the stage is when it is cancelled or halted, or another move starts. A position past the limits is refused |
| `camera` | `sensor` (640 × 480, 16 bits), `exposure`, `gain`, `roi`, `seed`, `frames` | `snap`: exposes, then returns the region of interest as a 16-bit greyscale PNG. The n-th frame after `seed` is set is the same on every run |

The stage's action is `halt`, not `stop`: teta-wot v0.2.0 can't make an action named `stop`.

```powershell
curl.exe -X POST http://127.0.0.1:8401/stage/move_to -H "content-type: application/json" -d '{\"x\": 2000}'
curl.exe http://127.0.0.1:8401/stage/position
curl.exe -X POST http://127.0.0.1:8401/camera/snap
```

Each `POST` answers with an invocation; `GET /action_invocations/<id>` follows it, `DELETE` cancels it, and `/action_invocations/<id>/output` is a snap's PNG.

## Status

0.1.0 is the first release, for tetera2 to pin; [CHANGELOG.md](CHANGELOG.md) says what each release holds. The simulator serves a stage and a camera, and starts as the core does; the checks and releases run as tetera2's do. Its token file isn't required of clients yet. Next in the plan: milestone 6, live devices.
