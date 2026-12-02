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

/// Posts `text` to `/voice/send` on `port` as a tab's `fetch` would (same origin) and gives the
/// response head and body.
fn post_send(port: u16, text: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("the server listens");
    let body = format!("text={text}");
    let request = format!(
        "POST /voice/send HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://127.0.0.1:{port}\r\n\
         Sec-Fetch-Site: same-origin\r\nSec-Fetch-Mode: cors\r\nSec-Fetch-Dest: empty\r\n\
         Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).expect("request sent");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("a timeout");
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    answer
}

/// Task 353, R2: a typed turn in flight (listen off) when Ctrl-C comes is answered before
/// `iter serve` returns: the server stops listening, but `serve` waits for the reply, which is in
/// the transcript when it returns. Fails today: `serve` returns about 0.5 s after Ctrl-C, while
/// the stand-in `claude` still thinks, and the reply is never written (the thread that would
/// write it dies with the process).
#[cfg(unix)]
#[test]
fn ctrl_c_waits_for_a_typed_voice_turn_in_flight() {
    if isolated_in(
        module_path!(),
        "ctrl_c_waits_for_a_typed_voice_turn_in_flight",
        None,
    ) {
        return;
    }
    let log = super::voice_tests::fake_claude("3");
    let dir = super::voice_tests::transcripts();
    let port = free_port();
    let (done, finished) = mpsc::channel();
    std::thread::spawn(move || {
        let result = crate::serve(port, false).map_err(|e| e.to_string());
        let _ = done.send((Instant::now(), result));
    });
    drop(open_live(port)); // the server is up
    let answer = post_send(port, "What+are+my+tasks%3F");
    assert!(answer.starts_with("HTTP/1.1 200"), "/voice/send: {answer}");
    let start = Instant::now();
    while !std::fs::read_to_string(&log).is_ok_and(|l| l.contains("ARGS: ")) {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "the stand-in claude never started"
        );
        std::thread::sleep(Duration::from_millis(50));
    }

    let interrupted = Instant::now();
    let kill = std::process::Command::new("kill")
        .args(["-INT", &std::process::id().to_string()])
        .status()
        .expect("kill runs");
    assert!(kill.success(), "SIGINT sent");
    if let Ok((stopped, result)) = finished.recv_timeout(Duration::from_millis(1500)) {
        let replied = super::voice_tests::newest_transcript(&dir)
            .and_then(|p| std::fs::read_to_string(p).ok())
            .unwrap_or_default();
        panic!(
            "`iter serve` returned {:?} after Ctrl-C with a typed turn in flight ({result:?}); \
             the transcript then:\n{replied}",
            stopped - interrupted
        );
    }
    let (_, result) = finished
        .recv_timeout(Duration::from_secs(15))
        .expect("`iter serve` returns once the reply came");
    assert!(result.is_ok(), "serve failed: {result:?}");
    let text = super::voice_tests::newest_transcript(&dir)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_default();
    assert!(
        text.contains(" What are my tasks?\n") && text.contains("**iter:** Noted."),
        "the reply is in the transcript when serve returns:\n{text}"
    );
}
