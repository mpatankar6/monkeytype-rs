//! `server [--dist DIR] [--db FILE] [--port N] [--host ADDR]`: the API and the built web app.

use std::net::SocketAddr;
use std::path::PathBuf;

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    let dist = PathBuf::from(value("--dist").unwrap_or_else(|| "dist".into()));
    let db = PathBuf::from(value("--db").unwrap_or_else(|| "monkeytype.db".into()));
    let port: u16 = value("--port").and_then(|p| p.parse().ok()).unwrap_or(8080);
    let host = value("--host").unwrap_or_else(|| "127.0.0.1".into());
    let addr: SocketAddr = format!("{host}:{port}").parse().map_err(std::io::Error::other)?;
    server::serve(dist, addr, db).await
}
