//! `iter serve` stops on Ctrl-C (R15 of task 347, round 2). Every open tab holds a `/live`
//! event stream that never ends, and topcoat's `serve` waits for open requests up to the router's
//! `shutdown_timeout` (30 s by default): with a tab open, Ctrl-C seemed to do nothing.
//!
//! Like `toast_tests`, the test runs again in a child process whose config folder and database
//! are a scratch folder; there the real [`crate::serve`] runs on a free port, a `/live` stream is
//! opened over TCP, and the child sends itself SIGINT (the terminal's Ctrl-C).

use super::toast_tests::isolated_in;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// A port free a moment ago on 127.0.0.1.
fn free_port() -> u16 {
    TcpListener::bind(("127.0.0.1", 0))
        .expect("a free port")
        .local_addr()
        .expect("its address")
        .port()
}

/// Opens `GET /live` on `port` (retrying while the server starts) and reads until the response
/// head and the first event came; returns the open connection.
fn open_live(port: u16) -> TcpStream {
    let start = Instant::now();
    let mut stream = loop {
        match TcpStream::connect(("127.0.0.1", port)) {
            Ok(s) => break s,
            Err(e) => {
                assert!(
                    start.elapsed() < Duration::from_secs(10),
                    "the server never listened: {e}"
                );
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    };
    let request = format!(
        "GET /live HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: text/event-stream\r\n\
         Sec-Fetch-Site: same-origin\r\nSec-Fetch-Mode: cors\r\nConnection: keep-alive\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).expect("request sent");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("a timeout");
    let mut seen = String::new();
    let mut buf = [0u8; 1024];
    while !seen.contains("data:") {
        let n = stream.read(&mut buf).expect("the stream answers");
        assert!(n > 0, "the stream closed at once: {seen}");
        seen.push_str(&String::from_utf8_lossy(&buf[..n]));
    }
    assert!(seen.starts_with("HTTP/1.1 200"), "/live answered: {seen}");
    assert!(seen.contains("text/event-stream"), "/live answered: {seen}");
    stream
}

/// R15: with a tab's `/live` stream open, Ctrl-C (SIGINT) stops `iter serve` within about a
/// second: `serve` returns. Fails today: topcoat waits up to its 30 s `shutdown_timeout` for the
/// stream, which never ends.
#[cfg(unix)]
#[test]
fn ctrl_c_stops_the_server_with_a_live_stream_open() {
    if isolated_in(
        module_path!(),
        "ctrl_c_stops_the_server_with_a_live_stream_open",
        None,
    ) {
        return;
    }
    let port = free_port();
    let (done, finished) = mpsc::channel();
    std::thread::spawn(move || {
        let result = crate::serve(port, false).map_err(|e| e.to_string());
        let _ = done.send((Instant::now(), result));
    });
    let live = open_live(port);

    let interrupted = Instant::now();
    let kill = std::process::Command::new("kill")
        .args(["-INT", &std::process::id().to_string()])
        .status()
        .expect("kill runs");
    assert!(kill.success(), "SIGINT sent");
    let (stopped, result) = finished
        .recv_timeout(Duration::from_secs(5))
        .unwrap_or_else(|_| {
            panic!(
                "`iter serve` still runs {:?} after Ctrl-C with a /live stream open",
                interrupted.elapsed()
            )
        });
    assert!(result.is_ok(), "serve failed: {result:?}");
    let took = stopped - interrupted;
    assert!(
        took < Duration::from_millis(1500),
        "Ctrl-C took {took:?} to stop the server (about a second at most)"
    );
    drop(live);
}
