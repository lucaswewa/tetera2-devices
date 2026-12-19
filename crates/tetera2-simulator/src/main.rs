//! `tetera2-simulator`: a simulated camera and stage, served as teta-wot Things, for development
//! and tetera2's end-to-end tests.
//!
//! So far it only says which version it is. It starts the way the core starts in D1.1, and its
//! Things come in D1.2 (tetera2's `docs/plan/tetera2-devices.md`).

use std::ffi::OsString;
use std::process::ExitCode;

/// What `--help` prints, and what a mistake on the command line is answered with.
const USAGE: &str = "\
Usage: tetera2-simulator [--version | --help]

  -V, --version  Print the version and exit
  -h, --help     Print this help and exit
";

/// The exit code for a command line the simulator can't follow.
const USAGE_ERROR: u8 = 2;

/// What the command line asks for.
#[derive(Debug, PartialEq, Eq)]
enum Request {
    Version,
    Help,
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match parse(&args) {
        Ok(Request::Version) => {
            println!("{}", version());
            ExitCode::SUCCESS
        }
        Ok(Request::Help) => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprint!("tetera2-simulator: {why}\n\n{USAGE}");
            ExitCode::from(USAGE_ERROR)
        }
    }
}

/// The name and version, as `--version` prints them: `tetera2-simulator 0.1.0`.
fn version() -> &'static str {
    concat!(env!("CARGO_PKG_NAME"), " ", env!("CARGO_PKG_VERSION"))
}

/// Reads the arguments, without the program's name.
fn parse(args: &[OsString]) -> Result<Request, String> {
    let mut args = args.iter().map(|arg| {
        arg.to_str()
            .ok_or_else(|| format!("the argument {arg:?} isn't valid Unicode"))
    });
    let request = match args.next().transpose()? {
        None => return Err("nothing to serve yet: the camera and stage come later".into()),
        Some("-V" | "--version") => Request::Version,
        Some("-h" | "--help") => Request::Help,
        Some(other) => return Err(format!("unknown argument `{other}`")),
    };
    match args.next().transpose()? {
        None => Ok(request),
        Some(extra) => Err(format!("unexpected argument `{extra}`")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_strs(args: &[&str]) -> Result<Request, String> {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        parse(&args)
    }

    #[test]
    fn reads_both_spellings_of_each_flag() {
        assert_eq!(parse_strs(&["--version"]), Ok(Request::Version));
        assert_eq!(parse_strs(&["-V"]), Ok(Request::Version));
        assert_eq!(parse_strs(&["--help"]), Ok(Request::Help));
        assert_eq!(parse_strs(&["-h"]), Ok(Request::Help));
    }

    #[test]
    fn refuses_no_arguments_an_unknown_one_and_one_too_many() {
        assert!(parse_strs(&[]).is_err());
        assert_eq!(
            parse_strs(&["--listen"]),
            Err("unknown argument `--listen`".into())
        );
        assert_eq!(
            parse_strs(&["--version", "--help"]),
            Err("unexpected argument `--help`".into())
        );
    }

    #[test]
    fn the_version_is_the_crates() {
        assert_eq!(
            version(),
            format!("tetera2-simulator {}", env!("CARGO_PKG_VERSION"))
        );
    }
}
