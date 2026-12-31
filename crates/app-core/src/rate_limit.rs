use std::num::NonZeroUsize;
use std::time::{Duration, Instant};

use lru::LruCache;
use reqwest::header::{HeaderMap, RETRY_AFTER};

/// Token bucket rate limiter (default Wallhaven: 45 req/min).
#[derive(Debug, Clone)]
pub struct TokenBucket {
    capacity: f64,
    tokens: f64,
    refill_per_sec: f64,
    last_refill: Instant,
}

impl TokenBucket {
    pub fn new(capacity: u32, refill_per_minute: u32, now: Instant) -> Self {
        let cap = capacity.max(1) as f64;
        Self {
            capacity: cap,
            tokens: cap,
            refill_per_sec: (refill_per_minute.max(1) as f64) / 60.0,
            last_refill: now,
        }
    }

    /// Wallhaven v1 public limit: 45 requests / minute.
    pub fn wallhaven_default(now: Instant) -> Self {
        Self::new(8, 45, now)
    }

    fn refill(&mut self, now: Instant) {
        if now <= self.last_refill {
            return;
        }
        let elapsed = now.duration_since(self.last_refill).as_secs_f64();
        self.tokens = (self.tokens + elapsed * self.refill_per_sec).min(self.capacity);
        self.last_refill = now;
    }

    /// Consumes a token and returns `Duration::ZERO` if allowed immediately,
    /// otherwise returns the minimum delay until the next token becomes ready.
    pub fn try_acquire(&mut self, now: Instant) -> Duration {
        self.refill(now);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            Duration::ZERO
        } else {
            let missing = 1.0 - self.tokens;
            Duration::from_secs_f64((missing / self.refill_per_sec).max(0.01))
        }
    }

    /// Atomically reserves one token slot and returns how long the caller must sleep
    /// before issuing the request. Unlike polling `try_acquire`, concurrent callers
    /// cannot bypass the rate limit when woken simultaneously.
    pub fn reserve(&mut self, now: Instant) -> Duration {
        self.refill(now);
        self.tokens -= 1.0;
        if self.tokens >= 0.0 {
            Duration::ZERO
        } else {
            Duration::from_secs_f64(((-self.tokens) / self.refill_per_sec).max(0.01))
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct RetryPolicy {
    pub max_retries: u32,
    pub base_delay_secs: u64,
    pub max_delay_secs: u64,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_retries: 2,
            base_delay_secs: 2,
            max_delay_secs: 30,
        }
    }
}

impl RetryPolicy {
    pub fn backoff_delay(&self, attempt: u32, retry_after_header: Option<u64>) -> Duration {
        let cap = self.max_delay_secs.max(1);
        if let Some(secs) = retry_after_header {
            return Duration::from_secs(secs.clamp(1, cap));
        }
        let exp = self.base_delay_secs.saturating_mul(1u64 << attempt.min(5));
        Duration::from_secs(exp.min(cap))
    }
}

/// Parses an integer `Retry-After` HTTP header value in seconds.
pub fn parse_retry_after_secs(headers: &HeaderMap) -> Option<u64> {
    headers
        .get(RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|s| s.clamp(1, 60))
}

/// Bounded in-memory LRU cache with per-entry TTL (used for 5-10 min API feed caching).
pub struct TtlCache<V> {
    inner: LruCache<String, (Instant, V)>,
    ttl: Duration,
}

impl<V: Clone> TtlCache<V> {
    pub fn new(max_entries: usize, ttl: Duration) -> Self {
        let cap = NonZeroUsize::new(max_entries).unwrap_or(NonZeroUsize::MIN);
        Self {
            inner: LruCache::new(cap),
            ttl,
        }
    }

    pub fn get(&mut self, key: &str, now: Instant) -> Option<V> {
        if let Some((inserted_at, value)) = self.inner.get(key) {
            if now.saturating_duration_since(*inserted_at) <= self.ttl {
                return Some(value.clone());
            }
            self.inner.pop(key);
        }
        None
    }

    pub fn insert(&mut self, key: String, value: V, now: Instant) {
        self.inner.put(key, (now, value));
    }

    pub fn clear(&mut self) {
        self.inner.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;

    #[test]
    fn token_bucket_bursts_then_throttles_and_refills() {
        let t0 = Instant::now();
        let mut bucket = TokenBucket::new(2, 60, t0); // 1 token/sec
        assert_eq!(bucket.try_acquire(t0), Duration::ZERO);
        assert_eq!(bucket.try_acquire(t0), Duration::ZERO);
        let wait = bucket.try_acquire(t0);
        assert!(wait >= Duration::from_millis(900) && wait <= Duration::from_millis(1100));

        let t1 = t0 + Duration::from_secs(1);
        assert_eq!(bucket.try_acquire(t1), Duration::ZERO);
    }

    #[test]
    fn retry_policy_respects_retry_after_and_exponential_cap() {
        let policy = RetryPolicy::default();
        assert_eq!(policy.backoff_delay(0, None), Duration::from_secs(2));
        assert_eq!(policy.backoff_delay(1, None), Duration::from_secs(4));
        assert_eq!(policy.backoff_delay(10, None), Duration::from_secs(30));
        assert_eq!(policy.backoff_delay(0, Some(7)), Duration::from_secs(7));

        let mut headers = HeaderMap::new();
        headers.insert(RETRY_AFTER, HeaderValue::from_static("5"));
        assert_eq!(parse_retry_after_secs(&headers), Some(5));
    }

    #[test]
    fn ttl_cache_expires_entries() {
        let t0 = Instant::now();
        let mut cache = TtlCache::new(4, Duration::from_secs(300));
        cache.insert("k1".into(), 42u32, t0);
        assert_eq!(cache.get("k1", t0 + Duration::from_secs(299)), Some(42));
        assert_eq!(cache.get("k1", t0 + Duration::from_secs(301)), None);
    }

    #[test]
    fn token_bucket_reserve_spaces_concurrent_callers_and_retry_respects_cap() {
        let t0 = Instant::now();
        let mut bucket = TokenBucket::new(1, 60, t0); // 1 token/sec
        assert_eq!(bucket.reserve(t0), Duration::ZERO);
        let d1 = bucket.reserve(t0);
        let d2 = bucket.reserve(t0);
        assert!(d1 >= Duration::from_millis(950) && d1 <= Duration::from_millis(1050));
        assert!(d2 >= Duration::from_millis(1950) && d2 <= Duration::from_millis(2050));

        let policy = RetryPolicy {
            max_retries: 2,
            base_delay_secs: 2,
            max_delay_secs: 10,
        };
        assert_eq!(policy.backoff_delay(0, Some(60)), Duration::from_secs(10));
    }
}
