//! The bus: every write that can change a task's state publishes the task's id, on unix sockets
//! in a `bus` folder beside `iter.db`, so a server can watch without polling.
//!
//! A listener binds a datagram socket `<pid>-<n>.sock` in the folder; [`publish`] sends the id to
//! every socket there. Publishing is best effort and never fails the write: no folder (nobody
//! ever listened), no listener, or a socket whose process died (it is removed) all mean nothing is
//! sent. Only iter's own writes are published: a change made outside iter (tmux killed by hand,
//! notes edited by hand) is not.
//!
//! Std only, and unix only: elsewhere nothing is sent and a listener cannot bind.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The bus folder of the database file `db_file`: `<its folder>/bus`.
pub fn dir_of(db_file: &Path) -> PathBuf {
    db_file.parent().unwrap_or(Path::new("")).join("bus")
}

/// Sends `task_id` to every listener of `bus_dir`. Never fails and makes no folder.
pub fn publish(bus_dir: &Path, task_id: i64) {
    #[cfg(unix)]
    unix::publish(bus_dir, task_id);
    #[cfg(not(unix))]
    let _ = (bus_dir, task_id);
}

/// A socket on a bus folder: the ids published there, one at a time. It is removed from the
/// folder when the listener is dropped.
pub struct Listener {
    #[cfg(unix)]
    socket: std::os::unix::net::UnixDatagram,
    path: PathBuf,
}

impl Listener {
    /// Makes the folder and a socket `<pid>-<n>.sock` in it.
    pub fn bind(bus_dir: &Path) -> io::Result<Listener> {
        #[cfg(unix)]
        {
            use std::sync::atomic::{AtomicU32, Ordering};
            static NEXT: AtomicU32 = AtomicU32::new(1);
            std::fs::create_dir_all(bus_dir)?;
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = bus_dir.join(format!("{}-{n}.sock", std::process::id()));
            let _ = std::fs::remove_file(&path);
            let socket = std::os::unix::net::UnixDatagram::bind(&path)?;
            Ok(Listener { socket, path })
        }
        #[cfg(not(unix))]
        {
            let _ = bus_dir;
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "the bus needs unix sockets",
            ))
        }
    }

    /// Waits for the next id: blocks until one comes. [`Listener::wake`] ends the wait with 0,
    /// which is never a task's id; none: the socket is broken.
    pub fn recv(&self) -> Option<i64> {
        #[cfg(unix)]
        {
            let _ = self.socket.set_read_timeout(None);
            self.read()
        }
        #[cfg(not(unix))]
        None
    }

    /// The next id, or none when none comes within `wait`.
    pub fn recv_timeout(&self, wait: Duration) -> Option<i64> {
        #[cfg(unix)]
        {
            // a zero timeout is an error for the socket
            let _ = self
                .socket
                .set_read_timeout(Some(wait.max(Duration::from_millis(1))));
            self.read()
        }
        #[cfg(not(unix))]
        {
            let _ = wait;
            None
        }
    }

    /// Ends a [`Listener::recv`] that waits (or the next one) with 0.
    pub fn wake(&self) {
        #[cfg(unix)]
        unix::send(&self.path, 0);
    }

    #[cfg(unix)]
    fn read(&self) -> Option<i64> {
        let mut bytes = [0u8; 8];
        loop {
            match self.socket.recv(&mut bytes) {
                Ok(8) => return Some(i64::from_le_bytes(bytes)),
                Ok(_) => continue,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => return None,
            }
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(unix)]
mod unix {
    use std::io;
    use std::os::unix::net::UnixDatagram;
    use std::path::Path;

    /// One datagram of 8 bytes to `path`; a socket that refuses it (nobody listens any more) is
    /// removed. A full buffer drops the id: the listener has plenty to read already.
    pub(super) fn send(path: &Path, id: i64) {
        let Ok(socket) = UnixDatagram::unbound() else {
            return;
        };
        let _ = socket.set_nonblocking(true);
        match socket.send_to(&id.to_le_bytes(), path) {
            Ok(_) => {}
            // not a socket that is gone: a full buffer, or a path this call cannot name
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::Interrupted
                        | io::ErrorKind::InvalidInput
                        | io::ErrorKind::PermissionDenied
                ) => {}
            Err(_) => {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    pub(super) fn publish(bus_dir: &Path, id: i64) {
        let Ok(entries) = std::fs::read_dir(bus_dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|x| x == "sock") {
                send(&path, id);
            }
        }
    }
}
