//! The command line every device server takes.

use std::ffi::OsString;
use std::net::SocketAddr;
use std::path::PathBuf;

use crate::Server;

/// What the command line asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// `--version`: print the name and version.
    Version,
    /// `--help`: print the usage.
    Help,
    /// `--managed`: serve as tetera2's sidecars are served (ADR-0004), with the token file in
    /// `token_dir` if it is given.
    Managed {
        /// `--token-dir`, in place of `%LOCALAPPDATA%\tetera2\tokens`.
        token_dir: Option<PathBuf>,
    },
    /// `--listen <address>`: serve on `address` until Ctrl-C.
    Listen(SocketAddr),
}

/// What `--help` prints, and what a mistake on the command line is answered with.
pub fn usage(server: &Server) -> String {
    format!(
        "\
Usage: {name} --managed [--token-dir <folder>]
       {name} --listen <address>
       {name} --version | --help

  --managed             Serve on 127.0.0.1, on a port of its own, as tetera2 starts it:
                        write a token file, then one ready line on stdout, and stop
                        when stdin closes
  --token-dir <folder>  With --managed, write the token file in <folder>, in place of
                        %LOCALAPPDATA%\\tetera2\\tokens
  --listen <address>    Serve on <address>, such as 127.0.0.1:8401, until Ctrl-C
  -V, --version         Print the version and exit
  -h, --help            Print this help and exit
",
        name = server.name
    )
}

/// Reads the arguments, without the program's name.
pub fn parse(args: &[OsString]) -> Result<Command, String> {
    let flag = |arg: &OsString| {
        arg.to_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("the argument {arg:?} isn't valid Unicode"))
    };
    if let [only] = args {
        match flag(only)?.as_str() {
            "-V" | "--version" => return Ok(Command::Version),
            "-h" | "--help" => return Ok(Command::Help),
            _ => {}
        }
    }
    let mut managed = false;
    let mut listen: Option<SocketAddr> = None;
    let mut token_dir: Option<PathBuf> = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let arg = flag(arg)?;
        let mut value = || args.next().ok_or_else(|| format!("`{arg}` needs a value"));
        match arg.as_str() {
            "--managed" if !managed => managed = true,
            "--listen" if listen.is_none() => {
                let text = flag(value()?)?;
                let address = text.parse().map_err(|_| {
                    format!("`{text}` isn't an address and a port, such as 127.0.0.1:8401")
                })?;
                listen = Some(address);
            }
            "--token-dir" if token_dir.is_none() => token_dir = Some(PathBuf::from(value()?)),
            "--managed" | "--listen" | "--token-dir" => {
                return Err(format!("`{arg}` is given twice"));
            }
            "-V" | "--version" | "-h" | "--help" => return Err(format!("`{arg}` goes alone")),
            _ => return Err(format!("unknown argument `{arg}`")),
        }
    }
    match (managed, listen) {
        (true, None) => Ok(Command::Managed { token_dir }),
        (false, Some(_)) if token_dir.is_some() => {
            Err("`--token-dir` goes with `--managed`".into())
        }
        (false, Some(address)) => Ok(Command::Listen(address)),
        (true, Some(_)) => Err("`--managed` and `--listen` don't go together".into()),
        (false, None) => Err("nothing to do: give `--managed` or `--listen <address>`".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_strs(args: &[&str]) -> Result<Command, String> {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        parse(&args)
    }

    #[test]
    fn version_and_help_go_alone() {
        assert_eq!(parse_strs(&["--version"]), Ok(Command::Version));
        assert_eq!(parse_strs(&["-V"]), Ok(Command::Version));
        assert_eq!(parse_strs(&["--help"]), Ok(Command::Help));
        assert_eq!(parse_strs(&["-h"]), Ok(Command::Help));
        assert_eq!(
            parse_strs(&["--managed", "--version"]),
            Err("`--version` goes alone".into())
        );
    }

    #[test]
    fn managed_takes_a_token_folder_on_either_side() {
        assert_eq!(
            parse_strs(&["--managed"]),
            Ok(Command::Managed { token_dir: None })
        );
        let in_tmp = Ok(Command::Managed {
            token_dir: Some(PathBuf::from(r"C:\tmp\tokens")),
        });
        assert_eq!(
            parse_strs(&["--managed", "--token-dir", r"C:\tmp\tokens"]),
            in_tmp
        );
        assert_eq!(
            parse_strs(&["--token-dir", r"C:\tmp\tokens", "--managed"]),
            in_tmp
        );
    }

    #[test]
    fn listen_takes_an_address_and_a_port() {
        assert_eq!(
            parse_strs(&["--listen", "0.0.0.0:8401"]),
            Ok(Command::Listen("0.0.0.0:8401".parse().unwrap()))
        );
        assert_eq!(
            parse_strs(&["--listen", "[::1]:0"]),
            Ok(Command::Listen("[::1]:0".parse().unwrap()))
        );
        assert!(parse_strs(&["--listen", "localhost"]).is_err());
        assert_eq!(
            parse_strs(&["--listen"]),
            Err("`--listen` needs a value".into())
        );
    }

    #[test]
    fn mistakes_are_refused() {
        let refused = |args: &[&str], why: &str| assert_eq!(parse_strs(args), Err(why.into()));
        refused(
            &[],
            "nothing to do: give `--managed` or `--listen <address>`",
        );
        refused(&["--serve"], "unknown argument `--serve`");
        refused(&["--managed", "--managed"], "`--managed` is given twice");
        refused(
            &["--managed", "--listen", "127.0.0.1:0"],
            "`--managed` and `--listen` don't go together",
        );
        refused(
            &["--listen", "127.0.0.1:0", "--token-dir", "t"],
            "`--token-dir` goes with `--managed`",
        );
        refused(
            &["--token-dir", "t"],
            "nothing to do: give `--managed` or `--listen <address>`",
        );
    }

    #[test]
    fn the_usage_names_the_server() {
        let server = Server {
            name: "tetera2-stage-x",
            version: "1.2.3",
        };
        assert!(usage(&server).starts_with("Usage: tetera2-stage-x --managed"));
    }
}
