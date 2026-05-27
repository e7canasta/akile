use std::sync::Arc;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

use crate::bus::ControlBus;

/// Exposes a ControlBus over a Unix domain socket.
#[derive(Clone)]
pub struct UnixTransport {
    bus: ControlBus,
}

impl UnixTransport {
    pub fn new(bus: ControlBus) -> Self {
        Self { bus }
    }

    /// Listen on a Unix socket. Spawns a task per connection.
    /// Protocol:
    ///   SUBSCRIBE <key_expr>\n   → stream matching entries as JSON lines
    ///   PUBLISH <key> <value>\n  → publish entry to bus
    ///   QUERY <key_expr>\n       → returns matching keys as JSON lines, then ".\n"
    pub async fn listen(self, path: impl AsRef<std::path::Path>) -> std::io::Result<()> {
        let path = path.as_ref();
        let _ = std::fs::remove_file(path);

        let listener = UnixListener::bind(path)?;
        log::info!("Control plane listening on {}", path.display());

        loop {
            let (stream, addr) = listener.accept().await?;
            log::debug!("Control client connected: {:?}", addr);

            let transport = self.clone();
            tokio::spawn(async move {
                if let Err(e) = transport.handle(stream).await {
                    log::debug!("Control client error: {}", e);
                }
            });
        }
    }

    async fn handle(self, stream: UnixStream) -> std::io::Result<()> {
        let (reader, mut writer) = stream.into_split();
        let mut lines = BufReader::new(reader).lines();

        while let Some(line) = lines.next_line().await? {
            let line = line.trim().to_string();
            if line.is_empty() {
                continue;
            }

            let parts: Vec<&str> = line.splitn(3, ' ').collect();
            match parts.as_slice() {
                ["SUBSCRIBE", expr] => {
                    let mut sub = match self.bus.subscribe(expr) {
                        Ok(s) => s,
                        Err(e) => {
                            let _ = writer
                                .write_all(format!("ERROR {}\n", e).as_bytes())
                                .await;
                            continue;
                        }
                    };
                    let ack = format!("OK subscribed to {}\n", expr);
                    writer.write_all(ack.as_bytes()).await?;

                    let writer = Arc::new(tokio::sync::Mutex::new(writer));
                    let w = writer.clone();
                    tokio::spawn(async move {
                        while let Some(entry) = sub.recv().await {
                            let json = serde_json::json!({
                                "key": entry.key.as_ref(),
                                "value": String::from_utf8_lossy(&entry.value),
                            });
                            let mut line = serde_json::to_string(&json).unwrap();
                            line.push('\n');
                            let mut guard = w.lock().await;
                            if guard.write_all(line.as_bytes()).await.is_err() {
                                break;
                            }
                        }
                    });
                    return Ok(());
                }
                ["PUBLISH", key, value] => {
                    self.bus.publish(*key, *value);
                    writer.write_all(b"OK\n").await?;
                }
                ["QUERY", expr] => {
                    match self.bus.query(expr).await {
                        Ok(results) => {
                            for (key, value) in &results {
                                let json = serde_json::json!({
                                    "key": key,
                                    "value": String::from_utf8_lossy(value),
                                });
                                let mut line = serde_json::to_string(&json).unwrap();
                                line.push('\n');
                                writer.write_all(line.as_bytes()).await?;
                            }
                            writer.write_all(b".\n").await?;
                        }
                        Err(e) => {
                            let _ = writer
                                .write_all(format!("ERROR {}\n", e).as_bytes())
                                .await;
                        }
                    }
                }
                _ => {
                    let _ = writer
                        .write_all(b"ERROR unknown command\n")
                        .await;
                }
            }
        }

        Ok(())
    }
}
