use std::collections::HashMap;
use std::sync::Arc;

use tokio::sync::{broadcast, RwLock};

use crate::key::KeyExpr;

type KeyValueStore = Arc<RwLock<HashMap<Arc<str>, Arc<[u8]>>>>;

/// A value published to the control bus.
#[derive(Debug, Clone)]
pub struct Entry {
    pub key: Arc<str>,
    pub value: Arc<[u8]>,
}

/// Errors from control bus operations.
#[derive(Debug, thiserror::Error)]
pub enum ControlError {
    #[error("invalid key expression: {0}")]
    InvalidKeyExpr(String),
}

/// The control bus — aggregate for in-process pub/sub with key expressions.
///
/// Single broadcast channel for live subscribers, plus a key-value store for queries.
/// Cheaply cloneable.
#[derive(Clone)]
pub struct ControlBus {
    tx: broadcast::Sender<Entry>,
    store: KeyValueStore,
}

impl ControlBus {
    pub fn new(capacity: usize) -> Self {
        let (tx, _) = broadcast::channel(capacity);
        Self {
            tx,
            store: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Publish a value to an exact key. Subscribers receive it. Store caches it.
    pub fn publish<K, V>(&self, key: K, value: V)
    where
        K: AsRef<str>,
        V: Into<Vec<u8>>,
    {
        let key: Arc<str> = Arc::from(key.as_ref());
        let value: Arc<[u8]> = Arc::from(value.into());

        let entry = Entry {
            key: key.clone(),
            value: value.clone(),
        };

        if let Ok(mut store) = self.store.try_write() {
            store.insert(key, value);
        }

        let _ = self.tx.send(entry);
    }

    /// Subscribe to entries matching a key expression.
    pub fn subscribe(&self, expr: &str) -> Result<Subscriber, ControlError> {
        let key_expr = KeyExpr::new(expr).map_err(|e| {
            ControlError::InvalidKeyExpr(e.to_string())
        })?;

        Ok(Subscriber {
            rx: self.tx.subscribe(),
            key_expr,
        })
    }

    /// Query current values for all keys matching an expression.
    pub async fn query(&self, expr: &str) -> Result<Vec<(String, Vec<u8>)>, ControlError> {
        let key_expr = KeyExpr::new(expr).map_err(|e| {
            ControlError::InvalidKeyExpr(e.to_string())
        })?;

        let store = self.store.read().await;
        let mut results: Vec<(String, Vec<u8>)> = store
            .iter()
            .filter(|(k, _)| key_expr.matches(k))
            .map(|(k, v)| (k.to_string(), v.to_vec()))
            .collect();
        results.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(results)
    }
}

impl Default for ControlBus {
    fn default() -> Self {
        Self::new(1024)
    }
}

impl std::fmt::Debug for ControlBus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ControlBus")
            .field("receiver_count", &self.tx.receiver_count())
            .finish()
    }
}

/// Receives entries matching a key expression.
pub struct Subscriber {
    pub rx: broadcast::Receiver<Entry>,
    pub key_expr: KeyExpr,
}

impl Subscriber {
    /// Receive the next matching entry. Returns `None` if channel is closed.
    pub async fn recv(&mut self) -> Option<Entry> {
        loop {
            match self.rx.recv().await {
                Ok(entry) => {
                    if self.key_expr.matches(&entry.key) {
                        return Some(entry);
                    }
                }
                Err(broadcast::error::RecvError::Closed) => return None,
                Err(broadcast::error::RecvError::Lagged(n)) => {
                    log::warn!("ControlBus subscriber lagged by {} messages", n);
                    continue;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn publish_and_subscribe_exact() {
        let bus = ControlBus::new(16);
        let mut sub = bus.subscribe("test/key").unwrap();

        bus.publish("test/key", "hello");
        let entry = sub.recv().await.unwrap();
        assert_eq!(entry.key.as_ref(), "test/key");
        assert_eq!(entry.value.as_ref(), b"hello");
    }

    #[tokio::test]
    async fn publish_and_subscribe_wildcard() {
        let bus = ControlBus::new(16);
        let mut sub = bus.subscribe("test/*/status").unwrap();

        bus.publish("test/foo/status", "running");
        let entry = sub.recv().await.unwrap();
        assert_eq!(entry.key.as_ref(), "test/foo/status");
        assert_eq!(entry.value.as_ref(), b"running");
    }

    #[tokio::test]
    async fn wildcard_filters_non_matching() {
        let bus = ControlBus::new(16);
        let mut sub = bus.subscribe("streams/*/status").unwrap();

        bus.publish("streams/other/metric", "42");
        bus.publish("streams/paddle/status", "running");

        let entry = sub.recv().await.unwrap();
        assert_eq!(entry.key.as_ref(), "streams/paddle/status");
    }

    #[tokio::test]
    async fn multi_wildcard_matches_deep() {
        let bus = ControlBus::new(16);
        let mut sub = bus.subscribe("adeline/v1/**").unwrap();

        bus.publish("adeline/v1/streams/paddle/status", "running");
        let entry = sub.recv().await.unwrap();
        assert_eq!(entry.key.as_ref(), "adeline/v1/streams/paddle/status");
    }

    #[tokio::test]
    async fn multiple_subscribers() {
        let bus = ControlBus::new(16);
        let mut sub1 = bus.subscribe("a/*/c").unwrap();
        let mut sub2 = bus.subscribe("a/b/*").unwrap();

        bus.publish("a/b/c", "both");

        let e1 = sub1.recv().await.unwrap();
        let e2 = sub2.recv().await.unwrap();
        assert_eq!(e1.value.as_ref(), b"both");
        assert_eq!(e2.value.as_ref(), b"both");
    }

    #[tokio::test]
    async fn query_recent() {
        let bus = ControlBus::new(16);
        bus.publish("streams/a/status", "running");
        bus.publish("streams/b/status", "stopped");

        let results = bus.query("streams/*/status").await.unwrap();
        assert_eq!(results.len(), 2);
    }

    #[tokio::test]
    async fn default_creates_valid_bus() {
        let bus = ControlBus::default();
        let mut sub = bus.subscribe("x").unwrap();
        bus.publish("x", "y");
        assert!(sub.recv().await.is_some());
    }
}
