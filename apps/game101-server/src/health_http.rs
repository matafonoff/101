//! Minimal HTTP `/health` and `/live` for orchestration (Docker, k8s, manual curls).
//! Zenoh queryable `game101/v1/health` remains the in-band check for Zenoh clients (HTTP probes above).

use std::io;
use std::net::SocketAddr;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tracing::{error, info, warn};

use crate::health::HealthStatus;

/// Binds `addr` and serves GET `/health` (JSON, 200 if [`HealthStatus::is_healthy`], else 503)
/// and GET `/live` (always 200 while this task is running).
pub fn spawn_health_http_server(addr: SocketAddr, health_rx: watch::Receiver<HealthStatus>) {
    tokio::spawn(async move {
        let listener = match TcpListener::bind(addr).await {
            Ok(l) => l,
            Err(e) => {
                error!(error = %e, %addr, "health HTTP bind failed");
                return;
            }
        };
        info!(%addr, "health HTTP listening (GET /health, GET /live)");

        loop {
            match listener.accept().await {
                Ok((mut stream, peer)) => {
                    let mut rx = health_rx.clone();
                    tokio::spawn(async move {
                        if let Err(e) = handle_connection(&mut stream, &mut rx).await {
                            warn!(?peer, error = %e, "health HTTP connection error");
                        }
                    });
                }
                Err(e) => warn!(error = %e, "health HTTP accept failed"),
            }
        }
    });
}

async fn handle_connection(
    stream: &mut tokio::net::TcpStream,
    health_rx: &mut watch::Receiver<HealthStatus>,
) -> io::Result<()> {
    let mut buf = [0u8; 2048];
    let n = stream.read(&mut buf).await?;
    if n == 0 {
        return Ok(());
    }
    let req = std::str::from_utf8(&buf[..n]).unwrap_or("");
    let line = req.lines().next().unwrap_or("");

    let is_get = line.starts_with("GET ");
    let is_head = line.starts_with("HEAD ");
    if !is_get && !is_head {
        stream
            .write_all(b"HTTP/1.1 405 Method Not Allowed\r\nConnection: close\r\n\r\n")
            .await?;
        return Ok(());
    }

    let path_part = line.split_whitespace().nth(1).unwrap_or("/");
    let path = path_part.split('?').next().unwrap_or(path_part);

    let response = match path {
        "/live" => {
            let body = r#"{"status":"live"}"#;
            if is_head {
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
            } else {
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
            }
        }
        "/health" => {
            let snap = health_rx.borrow().clone();
            let body = serde_json::to_string(&snap)
                .map_err(|e| io::Error::new(io::ErrorKind::Other, format!("serialize health: {e}")))?;
            let code = if snap.is_healthy() { 200 } else { 503 };
            let status = if code == 200 { "OK" } else { "Service Unavailable" };
            if is_head {
                format!(
                    "HTTP/1.1 {code} {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
            } else {
                format!(
                    "HTTP/1.1 {code} {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
            }
        }
        _ => {
            let msg = "Not Found";
            if is_head {
                format!(
                    "HTTP/1.1 404 Not Found\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    msg.len()
                )
            } else {
                format!(
                    "HTTP/1.1 404 Not Found\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{msg}",
                    msg.len()
                )
            }
        }
    };

    stream.write_all(response.as_bytes()).await?;
    Ok(())
}
