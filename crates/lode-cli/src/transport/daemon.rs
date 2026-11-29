#![deny(unsafe_code)]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::time::Duration;

use lode_core::ipc::{port_path, IpcRequest, IpcResponse};

/// Sends a blocking IPC command to `lode-daemon`, returning `None` if the
/// daemon is not reachable so callers can fall back to direct execution.
#[allow(dead_code)]
pub(crate) fn try_daemon_request(
    socket_path: &Path,
    token_path: &Path,
    command: &str,
) -> Option<IpcResponse> {
    let port_file = port_path(socket_path);
    let port: u16 = fs::read_to_string(&port_file).ok()?.trim().parse().ok()?;
    let token = fs::read_to_string(token_path)
        .ok()
        .map(|s| s.trim().to_string());
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(150)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(200)));

    let req = IpcRequest {
        command: command.to_string(),
        token,
    };
    let payload = serde_json::to_string(&req).ok()?;
    writeln!(stream, "{payload}").ok()?;
    stream.flush().ok()?;

    let mut line = String::new();
    let mut reader = BufReader::new(stream);
    reader.read_line(&mut line).ok()?;
    serde_json::from_str::<IpcResponse>(line.trim()).ok()
}
