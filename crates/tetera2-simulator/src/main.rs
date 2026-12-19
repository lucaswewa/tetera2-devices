//! `tetera2-simulator`: a simulated camera and stage, served as teta-wot Things, for development
//! and tetera2's end-to-end tests.
//!
//! It starts the way every device server does ([`tetera2_device`]): `--managed`, as tetera2
//! starts it, or `--listen <address>`. Its Things come in D1.2 (tetera2's
//! `docs/plan/tetera2-devices.md`); until then it serves none.

use std::process::ExitCode;

use tetera2_device::Server;

/// The simulator, as its command line and its ready line name it.
const SIMULATOR: Server = Server {
    name: env!("CARGO_PKG_NAME"),
    version: env!("CARGO_PKG_VERSION"),
};

fn main() -> ExitCode {
    tetera2_device::run(&SIMULATOR, |things| things)
}
