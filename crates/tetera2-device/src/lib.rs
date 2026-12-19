//! What tetera2's device servers share: their command line, how they start and how they stop.
//!
//! Each server is a binary of its own (CLAUDE.md), whose `main` hands its Things to [`run`].
//! They start the way the core does, so that tetera2's xtask starts them all alike:
//!
//! - **`--managed`** is the sidecar's contract, tetera2's ADR-0004: the server listens on
//!   127.0.0.1, on a port it picks; it writes a token file, readable only by the account it runs
//!   as; once it accepts connections, it writes one line on stdout, `{"ready": true, "version",
//!   "port", "pid", "token"}`, and nothing else there; it stops when its stdin closes, or on
//!   Ctrl-C;
//! - **`--listen <address>`** serves on a chosen address, for a server on the network, until
//!   Ctrl-C.
//!
//! The token isn't required of clients yet.

mod command_line;
mod ready;
mod token;

use std::ffi::OsString;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::process::ExitCode;

use teta_wot::server::{ThingServer, ThingServerBuilder, shutdown_signal};
use tokio::net::TcpListener;

pub use command_line::{Command, parse};

use ready::Announcing;
use token::TokenFile;

/// The exit code for a command line the server can't follow.
const USAGE_ERROR: u8 = 2;

/// A device server: the name and version it gives on its command line and in its ready line.
#[derive(Debug, Clone, Copy)]
pub struct Server {
    /// The binary's name, such as `tetera2-simulator`.
    pub name: &'static str,
    /// Its version: the workspace's.
    pub version: &'static str,
}

/// Runs the server as its command line asks: adds its Things with `things`, then serves them,
/// or prints its version or its usage. Returns the process's exit code.
pub fn run(
    server: &Server,
    things: impl FnOnce(ThingServerBuilder) -> ThingServerBuilder,
) -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let command = match parse(&args) {
        Ok(command) => command,
        Err(why) => {
            eprint!("{}: {why}\n\n{}", server.name, command_line::usage(server));
            return ExitCode::from(USAGE_ERROR);
        }
    };
    let served = match command {
        Command::Version => {
            println!("{} {}", server.name, server.version);
            return ExitCode::SUCCESS;
        }
        Command::Help => {
            print!("{}", command_line::usage(server));
            return ExitCode::SUCCESS;
        }
        Command::Managed { token_dir } => serve(server, things, |s, t| managed(s, t, token_dir)),
        Command::Listen(address) => serve(server, things, |s, t| listen(s, t, address)),
    };
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{}: {why}", server.name);
            ExitCode::FAILURE
        }
    }
}

/// Builds the server's Things, and serves them as `how` says, on a runtime of its own.
fn serve<F>(
    server: &Server,
    things: impl FnOnce(ThingServerBuilder) -> ThingServerBuilder,
    how: impl FnOnce(Server, ThingServer) -> F,
) -> Result<(), String>
where
    F: Future<Output = Result<(), String>>,
{
    let builder = ThingServer::builder().api_info(server.name, server.version);
    let things = things(builder)
        .build()
        .map_err(|e| format!("its Things can't be built: {e}"))?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("no runtime: {e}"))?;
    runtime.block_on(how(*server, things))
}

/// `--managed`: serves on 127.0.0.1, on a port of its own, writes its token file, then its ready
/// line once it accepts connections, and stops when stdin closes or on Ctrl-C.
async fn managed(
    server: Server,
    things: ThingServer,
    token_dir: Option<PathBuf>,
) -> Result<(), String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .map_err(|e| format!("couldn't listen on 127.0.0.1: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("no local address: {e}"))?
        .port();
    let dir = match token_dir {
        Some(dir) => dir,
        None => token::default_dir(std::env::var_os("LOCALAPPDATA"))?,
    };
    let token = TokenFile::create(&dir, server.name)?;
    let line = ready::line(server.version, port, std::process::id(), token.path());
    let stop = async {
        tokio::select! {
            () = ready::stdin_closed() => {}
            () = shutdown_signal() => {}
        }
    };
    let listener = Announcing::new(listener, move || ready::write_line(&line));
    let served = things.serve_with_listener(listener, stop).await;
    // The token goes with the server, whether it stopped or failed.
    drop(token);
    served.map_err(|e| e.to_string())
}

/// `--listen <address>`: serves on `address` until Ctrl-C, and says where on stderr once it
/// accepts connections.
async fn listen(server: Server, things: ThingServer, address: SocketAddr) -> Result<(), String> {
    let listener = TcpListener::bind(address)
        .await
        .map_err(|e| format!("couldn't listen on {address}: {e}"))?;
    let local = listener
        .local_addr()
        .map_err(|e| format!("no local address: {e}"))?;
    let Server { name, version } = server;
    let listener = Announcing::new(listener, move || {
        eprintln!("{name} {version}: serving on http://{local}; Ctrl-C stops it");
    });
    things
        .serve_with_listener(listener, shutdown_signal())
        .await
        .map_err(|e| e.to_string())
}
