//! The managed mode's two signals to the program that started it (tetera2's ADR-0004): the
//! ready line it reads, and its stdin, whose closing asks the server to stop.

use std::io::{Read, Write};
use std::net::SocketAddr;
use std::path::Path;

use teta_wot::http::axum::serve::Listener;
use tokio::net::{TcpListener, TcpStream};

/// The ready line: `{"ready": true, "version", "port", "pid", "token"}`, the token being the
/// token file's absolute path.
pub fn line(version: &str, port: u16, pid: u32, token: &Path) -> String {
    serde_json::json!({
        "ready": true,
        "version": version,
        "port": port,
        "pid": pid,
        "token": token,
    })
    .to_string()
}

/// Writes the ready line on stdout, alone, and flushes it at once: the program that started the
/// server waits for it.
pub fn write_line(line: &str) {
    let mut stdout = std::io::stdout().lock();
    if let Err(e) = writeln!(stdout, "{line}").and_then(|()| stdout.flush()) {
        eprintln!("couldn't write the ready line: {e}");
    }
}

/// Completes when stdin closes: when the program that started the server closes its end, or
/// ends. What comes on stdin before that is read and dropped.
pub async fn stdin_closed() {
    let (closed, wait) = tokio::sync::oneshot::channel::<()>();
    // A thread of its own: reading stdin blocks, and a blocking task would hold the runtime open
    // when the server stops for another reason.
    let reader = std::thread::Builder::new()
        .name("stdin".into())
        .spawn(move || {
            let mut stdin = std::io::stdin().lock();
            let mut dropped = [0; 256];
            loop {
                match stdin.read(&mut dropped) {
                    Ok(0) => break,
                    Ok(_) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
            let _ = closed.send(());
        });
    if reader.is_ok() {
        let _ = wait.await;
    } else {
        // Without the thread, only Ctrl-C stops the server.
        std::future::pending::<()>().await;
    }
}

/// A listener that announces, once, that the server accepts connections: teta-wot asks it for
/// its first connection only once every Thing has started, so what it says is true by the time
/// it is read.
pub struct Announcing<F> {
    inner: TcpListener,
    announce: Option<F>,
}

impl<F: FnOnce() + Send + 'static> Announcing<F> {
    /// `inner`, announced by `announce`.
    pub fn new(inner: TcpListener, announce: F) -> Self {
        Self {
            inner,
            announce: Some(announce),
        }
    }
}

impl<F: FnOnce() + Send + 'static> Listener for Announcing<F> {
    type Io = TcpStream;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (TcpStream, SocketAddr) {
        if let Some(announce) = self.announce.take() {
            announce();
        }
        Listener::accept(&mut self.inner).await
    }

    fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.inner.local_addr()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ready_line_is_adr_0004s() {
        let token =
            Path::new(r"C:\Users\me\AppData\Local\tetera2\tokens\tetera2-simulator-7.token");
        let text = line("0.1.0", 53647, 7, token);
        assert!(!text.contains('\n'), "one line: {text}");
        let ready: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            ready,
            serde_json::json!({
                "ready": true,
                "version": "0.1.0",
                "port": 53647,
                "pid": 7,
                "token": r"C:\Users\me\AppData\Local\tetera2\tokens\tetera2-simulator-7.token",
            })
        );
    }

    #[tokio::test]
    async fn the_listener_announces_once_when_first_asked_to_accept() {
        let inner = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = inner.local_addr().unwrap();
        let (said, mut heard) = tokio::sync::mpsc::unbounded_channel();
        let mut listener = Announcing::new(inner, move || said.send("ready").unwrap());
        assert!(heard.try_recv().is_err(), "nothing said before accepting");
        for _ in 0..2 {
            let (accepted, _) = tokio::join!(listener.accept(), TcpStream::connect(address));
            drop(accepted);
        }
        assert_eq!(heard.recv().await, Some("ready"));
        assert!(heard.try_recv().is_err(), "said once");
    }
}
