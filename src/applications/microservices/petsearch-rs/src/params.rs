//! The original's `ParameterRefreshManager`: SSM parameter values cached per name and
//! fetched again once they are older than `CONFIG_REFRESH_INTERVAL` seconds (default 300).

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// Milliseconds since the epoch (`System.currentTimeMillis()`).
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

pub fn system_clock() -> Clock {
    Arc::new(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    })
}

/// The refresh interval in milliseconds, from `CONFIG_REFRESH_INTERVAL` in seconds.
/// Like the original's `Long.parseLong`, anything but an integer is a startup error.
pub fn parse_refresh_interval(value: Option<&str>) -> anyhow::Result<i64> {
    let seconds = match value {
        None => 300,
        Some(v) => v
            .parse::<i64>()
            .map_err(|e| anyhow::anyhow!("invalid CONFIG_REFRESH_INTERVAL {v:?}: {e}"))?,
    };
    Ok(seconds.saturating_mul(1000))
}

/// `-1` seconds disables refreshing.
pub const DISABLED: i64 = -1000;

struct Cached {
    value: String,
    timestamp: i64,
}

pub struct ParameterRefreshManager {
    refresh_interval: i64,
    cache: RwLock<HashMap<String, Cached>>,
    clock: Clock,
}

impl ParameterRefreshManager {
    pub fn new(refresh_interval_ms: i64, clock: Clock) -> Self {
        tracing::info!(
            "Parameter refresh interval set to {} ms ({})",
            refresh_interval_ms,
            if refresh_interval_ms == DISABLED {
                "disabled".to_string()
            } else {
                format!("{} seconds", refresh_interval_ms / 1000)
            }
        );
        Self {
            refresh_interval: refresh_interval_ms,
            cache: RwLock::new(HashMap::new()),
            clock,
        }
    }

    pub fn cached(&self, key: &str) -> Option<String> {
        let cache = self.cache.read().unwrap_or_else(|e| e.into_inner());
        cache.get(key).map(|c| c.value.clone())
    }

    pub fn cache(&self, key: &str, value: String) {
        let timestamp = (self.clock)();
        let mut cache = self.cache.write().unwrap_or_else(|e| e.into_inner());
        cache.insert(key.to_string(), Cached { value, timestamp });
        tracing::debug!("Cached parameter: {key}");
    }

    /// DECIDED by Chris (chrisking/claudefoundry#51, finding r-0002): with `CONFIG_REFRESH_INTERVAL=-1`
    /// each parameter is fetched once on first use and never refreshed. This deliberately differs
    /// from the original, whose -1 never fetches and answers every search with 500.
    ///
    /// Whether `key` must be fetched from SSM. A value never fetched must be, even with
    /// refreshing disabled (the original would use `null` then; see the README).
    pub fn should_refresh(&self, key: &str) -> bool {
        let cache = self.cache.read().unwrap_or_else(|e| e.into_inner());
        let Some(cached) = cache.get(key) else {
            return true;
        };
        if self.refresh_interval == DISABLED {
            return false;
        }
        let elapsed = (self.clock)() - cached.timestamp;
        let refresh = elapsed > self.refresh_interval;
        if refresh {
            tracing::info!("Parameter {key} needs refresh (elapsed: {elapsed} ms)");
        }
        refresh
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicI64, Ordering};

    fn manual_clock() -> (Arc<AtomicI64>, Clock) {
        let now = Arc::new(AtomicI64::new(1_000_000));
        let n = now.clone();
        (now, Arc::new(move || n.load(Ordering::SeqCst)))
    }

    #[test]
    fn interval_parsing() {
        assert_eq!(parse_refresh_interval(None).unwrap(), 300_000);
        assert_eq!(parse_refresh_interval(Some("5")).unwrap(), 5_000);
        assert_eq!(parse_refresh_interval(Some("-1")).unwrap(), DISABLED);
        assert!(parse_refresh_interval(Some("")).is_err());
        assert!(parse_refresh_interval(Some(" 5")).is_err());
        assert!(parse_refresh_interval(Some("5s")).is_err());
    }

    #[test]
    fn refreshes_after_the_interval() {
        let (now, clock) = manual_clock();
        let m = ParameterRefreshManager::new(300_000, clock);
        assert!(m.should_refresh("/p/a"));
        assert_eq!(m.cached("/p/a"), None);
        m.cache("/p/a", "v1".into());
        assert!(!m.should_refresh("/p/a"));
        assert_eq!(m.cached("/p/a").as_deref(), Some("v1"));
        now.fetch_add(300_000, Ordering::SeqCst);
        assert!(
            !m.should_refresh("/p/a"),
            "refresh only once strictly older"
        );
        now.fetch_add(1, Ordering::SeqCst);
        assert!(m.should_refresh("/p/a"));
        m.cache("/p/a", "v2".into());
        assert!(!m.should_refresh("/p/a"));
        assert_eq!(m.cached("/p/a").as_deref(), Some("v2"));
        assert!(m.should_refresh("/p/b"), "keys are cached independently");
    }

    #[test]
    fn disabled_refresh_keeps_the_first_value() {
        let (now, clock) = manual_clock();
        let m = ParameterRefreshManager::new(DISABLED, clock);
        assert!(m.should_refresh("/p/a"));
        m.cache("/p/a", "v".into());
        now.fetch_add(10_000_000, Ordering::SeqCst);
        assert!(!m.should_refresh("/p/a"));
    }

    #[test]
    fn zero_interval_refreshes_every_time_the_clock_moves() {
        let (now, clock) = manual_clock();
        let m = ParameterRefreshManager::new(0, clock);
        m.cache("/p/a", "v".into());
        assert!(!m.should_refresh("/p/a"));
        now.fetch_add(1, Ordering::SeqCst);
        assert!(m.should_refresh("/p/a"));
    }
}
