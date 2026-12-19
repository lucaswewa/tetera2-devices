//! The simulator started as tetera2 starts it: `--managed`, its ready line read, its port
//! answering, its token file read, and stopped by closing its stdin. And `--listen`, serving the
//! stage and the camera.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How long a server has to say it is ready (tetera2's ADR-0004).
const READY_WITHIN: Duration = Duration::from_secs(30);

/// How long a server has to stop once its stdin closes, before tetera2 kills it (ADR-0004).
const STOPS_WITHIN: Duration = Duration::from_secs(5);

/// The simulator, started with `args`, its stdin and stdout piped.
fn start(args: &[&str]) -> Child {
    Command::new(env!("CARGO_BIN_EXE_tetera2-simulator"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the simulator starts")
}

/// The first line of `from`, waited for until `within`.
fn first_line(from: impl Read + Send + 'static, within: Duration) -> String {
    let (line, got) = mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        let _ = BufReader::new(from).read_line(&mut text);
        let _ = line.send(text);
    });
    got.recv_timeout(within)
        .expect("a line within the time allowed")
}

/// Waits for `child` to end, until `within`.
fn ended(child: &mut Child, within: Duration) -> Option<ExitStatus> {
    let deadline = Instant::now() + within;
    loop {
        if let Some(status) = child.try_wait().expect("the simulator's status") {
            return Some(status);
        }
        if Instant::now() > deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The status line of a `GET` of `path` on 127.0.0.1:`port`.
fn get(port: u16, path: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("the port answers");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response.lines().next().unwrap_or_default().to_owned()
}

/// A folder of the test's own, emptied.
fn folder(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tetera2-simulator-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn managed_it_says_it_is_ready_answers_and_stops_when_stdin_closes() {
    let tokens = folder("managed");
    let mut child = start(&["--managed", "--token-dir", tokens.to_str().unwrap()]);

    let line = first_line(child.stdout.take().unwrap(), READY_WITHIN);
    let ready: serde_json::Value = serde_json::from_str(line.trim()).expect("a JSON line");
    assert_eq!(ready["ready"], true, "{line}");
    assert_eq!(ready["version"], env!("CARGO_PKG_VERSION"), "{line}");
    assert_eq!(ready["pid"], child.id(), "{line}");
    let port = ready["port"].as_u64().expect("a port") as u16;
    assert_ne!(port, 0, "{line}");

    let token = PathBuf::from(ready["token"].as_str().expect("the token's path"));
    assert!(token.is_absolute(), "{line}");
    assert_eq!(
        token.parent(),
        Some(std::path::absolute(&tokens).unwrap().as_path())
    );
    let secret = std::fs::read_to_string(&token).expect("the token file is readable");
    assert_eq!(secret.trim().len(), 64, "{secret}");

    assert_eq!(get(port, "/.well-known/wot"), "HTTP/1.1 200 OK");

    drop(child.stdin.take());
    let status = ended(&mut child, STOPS_WITHIN);
    if status.is_none() {
        let _ = child.kill();
    }
    let status = status.expect("stopped within 5 s of its stdin closing");
    assert!(status.success(), "{status}");
    assert!(!token.exists(), "the token file goes with the server");
    std::fs::remove_dir_all(&tokens).unwrap();
}

#[test]
fn listening_it_says_where_on_stderr_and_answers() {
    let mut child = start(&["--listen", "127.0.0.1:0"]);
    let line = first_line(child.stderr.take().unwrap(), READY_WITHIN);
    let port = served_port(&line).unwrap_or_else(|| panic!("where it serves: {line}"));
    for path in ["/.well-known/wot", "/stage/position", "/camera/sensor"] {
        assert_eq!(get(port, path), "HTTP/1.1 200 OK", "{path}");
    }
    // Only Ctrl-C stops a listening server, which a test can't send it.
    child.kill().unwrap();
    child.wait().unwrap();
}

/// The port in `tetera2-simulator 0.1.0: serving on http://127.0.0.1:<port>; …`.
fn served_port(line: &str) -> Option<u16> {
    let rest = line.split_once("serving on http://127.0.0.1:")?.1;
    rest.split(';').next()?.parse().ok()
}

#[test]
fn managed_refuses_a_token_folder_it_cannot_make() {
    // A file where the folder should be.
    let dir = folder("unmakeable");
    std::fs::create_dir_all(&dir).unwrap();
    let file: &Path = &dir.join("a-file");
    std::fs::write(file, b"").unwrap();
    let mut child = start(&[
        "--managed",
        "--token-dir",
        file.join("tokens").to_str().unwrap(),
    ]);
    let status = ended(&mut child, READY_WITHIN).expect("it ends");
    assert_eq!(status.code(), Some(1), "{status}");
    let mut stdout = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut stdout)
        .unwrap();
    assert!(stdout.is_empty(), "no ready line: {stdout}");
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    assert!(
        stderr.starts_with("tetera2-simulator: the token file"),
        "{stderr}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
