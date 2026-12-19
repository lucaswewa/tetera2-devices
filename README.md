# tetera2-devices

The device servers of [tetera2](https://github.com/lucaswewa/tetera2): each a [teta-wot](https://github.com/lucaswewa/teta-wot) server of Things in a process of its own, so a vendor's SDK that crashes doesn't take the core down. The core is a client of their Things. tetera2 pins their releases, and its end-to-end tests run the simulator beside the core ([ADR-0003](https://github.com/lucaswewa/tetera2/blob/main/docs/adr/0003-repositories-pins-and-deliverables.md)).

## What's here

```
crates/tetera2-simulator/  a simulated camera and stage, for development and the end-to-end tests
deny.toml                  the licences, advisories and sources allowed: tetera2's list
CLAUDE.md                  how a change is made and checked here
```

The architecture, its decisions and this repository's plan are tetera2's: [`docs/architecture.md`](https://github.com/lucaswewa/tetera2/blob/main/docs/architecture.md), [`docs/adr/`](https://github.com/lucaswewa/tetera2/blob/main/docs/adr/README.md) and [`docs/plan/tetera2-devices.md`](https://github.com/lucaswewa/tetera2/blob/main/docs/plan/tetera2-devices.md).

The plan adds `tetera2-device`, which the servers share: their command line, the ready line, the Things' common properties. Later come a server for each vendor's device, `tetera2-camera-<vendor>` or `tetera2-stage-<vendor>`, with its SDK behind a feature of its own.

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
| `cargo run -p tetera2-simulator -- --version` | the simulator's version |
| `cargo test --workspace` | the tests |
| CLAUDE.md, Checks | the checks to run before each commit |

## Status

A scaffold: the simulator prints its version, and nothing more. Next in the plan: local CI and releases, as tetera2 has them (D0.2); the servers started the way the core is (D1.1); the simulated camera and stage (D1.2); and release 0.1.0, for tetera2 to pin (D1.3).
