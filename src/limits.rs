use super::{Error, err};
use serde::Deserialize;
use std::sync::Arc;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Limits {
    pub max_websockets: usize,
    pub max_connections_per_host: usize,
    pub max_connections_per_ip: usize,
    pub max_attempts_per_minute: usize,
    pub max_hosts: usize,
    pub max_devices_per_host: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            // Paseo defaults to 100 acceptors x 500 connections.
            max_websockets: 50_000,
            max_connections_per_host: 0,
            max_connections_per_ip: 0,
            max_attempts_per_minute: 0,
            max_hosts: 0,
            max_devices_per_host: 0,
        }
    }
}

pub(super) fn full(count: usize, limit: usize) -> bool {
    limit != 0 && count >= limit
}

pub(super) struct Budget(Option<Arc<Semaphore>>);

impl Budget {
    pub fn new(max: usize) -> std::io::Result<Self> {
        if max > Semaphore::MAX_PERMITS || matches!(max, 1 | 2) {
            return Err(std::io::Error::other(
                "limits.max_websockets must be 0 or at least 3 and fit the platform semaphore",
            ));
        }
        Ok(Self((max != 0).then(|| Arc::new(Semaphore::new(max)))))
    }
    pub fn reserve(&self, count: u32) -> Result<Option<OwnedSemaphorePermit>, Error> {
        self.0
            .as_ref()
            .map(|s| {
                s.clone()
                    .try_acquire_many_owned(count)
                    .map_err(|_| err(503, "relay_capacity"))
            })
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_config_keeps_defaults() {
        let cfg: Limits = toml::from_str("max_connections_per_ip = 8").unwrap();
        assert_eq!(cfg.max_websockets, 50_000);
        assert_eq!(cfg.max_connections_per_ip, 8);
        assert!(!full(usize::MAX, cfg.max_attempts_per_minute));
        assert!(toml::from_str::<Limits>("max_websocket = 10").is_err());
        assert!(toml::from_str::<Limits>("max_hosts = -1").is_err());
    }
    #[test]
    fn reserves_both_legs_and_releases_together() {
        let budget = Budget::new(4).unwrap();
        let _control = budget.reserve(1).unwrap();
        let pair = budget.reserve(2).unwrap();
        assert!(budget.reserve(2).is_err());
        let _other_control = budget.reserve(1).unwrap();
        assert!(budget.reserve(1).is_err());
        drop(pair);
        assert!(budget.reserve(2).is_ok());
        assert!(Budget::new(0).unwrap().reserve(2).unwrap().is_none());
        assert!(Budget::new(2).is_err());
        assert!(Budget::new(usize::MAX).is_err());
    }
}
