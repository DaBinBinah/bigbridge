// 本文件来自 ccMesh（Copyright 2026 VkRainB，Apache-2.0），已由大桥 BigBridge 修改。
//! 平台熔断器：只管“平台坏了”（断网、超时、服务器出错）。限流和失效记在每把 Key 上，不在这里。
//!
//! 三态 Closed/Open/HalfOpen：连续失败或错误率过高 → Open；冷却后放行一个真实请求当探测
//! （半开单许可防雪崩），成功够次数才恢复。请求驱动，没有后台轮询。
//! 时间相关方法接收 `now: Instant`，方便测试。

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// 请求来自哪种接口。Claude 类软件一次任务请求多，阈值放宽。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboundKind {
    Claude,
    OpenAi,
}

#[derive(Debug, Clone, Copy)]
pub struct CircuitBreakerConfig {
    /// 连续失败达此次数 → Open。
    pub failure_threshold: u32,
    /// HalfOpen 成功达此次数 → Closed。
    pub success_threshold: u32,
    /// Open → HalfOpen 的冷却时长。
    pub timeout: Duration,
    /// 错误率阈值（0~1）。
    pub error_rate_threshold: f64,
    /// 计算错误率的最小样本数。
    pub min_requests: u32,
}

impl Default for CircuitBreakerConfig {
    fn default() -> Self {
        Self {
            failure_threshold: 4,
            success_threshold: 2,
            timeout: Duration::from_secs(60),
            error_rate_threshold: 0.6,
            min_requests: 10,
        }
    }
}

impl CircuitBreakerConfig {
    pub fn claude() -> Self {
        Self {
            failure_threshold: 8,
            success_threshold: 3,
            timeout: Duration::from_secs(90),
            error_rate_threshold: 0.7,
            min_requests: 15,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum CircuitState {
    #[default]
    Closed,
    Open,
    HalfOpen,
}

/// 发请求前的许可结果。`used_half_open_permit` 必须在请求结束时传回 `record_*`，释放半开名额。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AllowResult {
    pub allowed: bool,
    pub used_half_open_permit: bool,
}

#[derive(Debug, Default)]
struct BreakerInner {
    state: CircuitState,
    consecutive_failures: u32,
    consecutive_successes: u32,
    total_requests: u32,
    failed_requests: u32,
    half_open_in_flight: u32,
    opened_at: Option<Instant>,
    /// 跳闸当时定下的冷却；之后换别的接口来请求也不会提前半开。
    cooldown: Duration,
}

impl BreakerInner {
    fn open(&mut self, now: Instant, cooldown: Duration) {
        self.state = CircuitState::Open;
        self.opened_at = Some(now);
        self.cooldown = cooldown;
        self.half_open_in_flight = 0;
        self.consecutive_successes = 0;
    }

    /// Open 且冷却到期 → 惰性转 HalfOpen。
    fn maybe_half_open(&mut self, now: Instant) {
        if self.state == CircuitState::Open && self.remaining(now).is_zero() {
            self.state = CircuitState::HalfOpen;
            self.half_open_in_flight = 0;
            self.consecutive_successes = 0;
        }
    }

    fn remaining(&self, now: Instant) -> Duration {
        match (self.state, self.opened_at) {
            (CircuitState::Open, Some(t)) => self
                .cooldown
                .saturating_sub(now.saturating_duration_since(t)),
            _ => Duration::ZERO,
        }
    }

    fn release(&mut self, used_permit: bool) {
        if used_permit {
            self.half_open_in_flight = self.half_open_in_flight.saturating_sub(1);
        }
    }
}

/// 按平台 id 存的熔断器，只在内存里。
pub struct BreakerRegistry {
    config_default: CircuitBreakerConfig,
    config_claude: CircuitBreakerConfig,
    inner: Mutex<HashMap<i64, BreakerInner>>,
}

impl BreakerRegistry {
    pub fn new() -> Self {
        Self::with_configs(
            CircuitBreakerConfig::default(),
            CircuitBreakerConfig::claude(),
        )
    }

    pub fn with_configs(default: CircuitBreakerConfig, claude: CircuitBreakerConfig) -> Self {
        Self {
            config_default: default,
            config_claude: claude,
            inner: Mutex::new(HashMap::new()),
        }
    }

    fn cfg_for(&self, inbound: InboundKind) -> &CircuitBreakerConfig {
        match inbound {
            InboundKind::Claude => &self.config_claude,
            InboundKind::OpenAi => &self.config_default,
        }
    }

    /// 平台还要歇多久；零表示现在可以试。
    pub fn remaining(&self, id: i64, now: Instant) -> Duration {
        let g = self.inner.lock().unwrap();
        g.get(&id).map(|b| b.remaining(now)).unwrap_or_default()
    }

    /// 发请求前取许可。HalfOpen 同一时刻只放行 1 个探测。
    pub fn allow_request(&self, id: i64, now: Instant) -> AllowResult {
        let mut g = self.inner.lock().unwrap();
        let b = g.entry(id).or_default();
        b.maybe_half_open(now);
        let (allowed, used_half_open_permit) = match b.state {
            CircuitState::Closed => (true, false),
            CircuitState::Open => (false, false),
            CircuitState::HalfOpen if b.half_open_in_flight == 0 => {
                b.half_open_in_flight = 1;
                (true, true)
            }
            CircuitState::HalfOpen => (false, false),
        };
        AllowResult {
            allowed,
            used_half_open_permit,
        }
    }

    /// 记录成功。返回状态有没有变。
    pub fn record_success(&self, id: i64, used_permit: bool, inbound: InboundKind) -> bool {
        let cfg = self.cfg_for(inbound);
        let mut g = self.inner.lock().unwrap();
        let b = g.entry(id).or_default();
        b.release(used_permit);
        b.total_requests = b.total_requests.saturating_add(1);
        b.consecutive_failures = 0;
        if b.state == CircuitState::HalfOpen {
            b.consecutive_successes += 1;
            if b.consecutive_successes >= cfg.success_threshold {
                *b = BreakerInner::default();
                return true;
            }
        }
        false
    }

    /// 记录平台故障。返回状态有没有变。
    pub fn record_failure(
        &self,
        id: i64,
        used_permit: bool,
        now: Instant,
        inbound: InboundKind,
    ) -> bool {
        let cfg = self.cfg_for(inbound);
        let mut g = self.inner.lock().unwrap();
        let b = g.entry(id).or_default();
        b.release(used_permit);
        b.total_requests = b.total_requests.saturating_add(1);
        b.failed_requests = b.failed_requests.saturating_add(1);
        b.consecutive_successes = 0;
        b.consecutive_failures = b.consecutive_failures.saturating_add(1);
        let trip = match b.state {
            CircuitState::HalfOpen => true,
            CircuitState::Open => false,
            CircuitState::Closed => {
                let too_many = b.total_requests >= cfg.min_requests
                    && f64::from(b.failed_requests) / f64::from(b.total_requests)
                        >= cfg.error_rate_threshold;
                b.consecutive_failures >= cfg.failure_threshold || too_many
            }
        };
        if trip {
            b.open(now, cfg.timeout);
        }
        trip
    }

    /// 与平台好坏无关的结果（限流、请求本身有错、被取消）：只归还半开名额。
    pub fn record_neutral(&self, id: i64, used_permit: bool) {
        if let Some(b) = self.inner.lock().unwrap().get_mut(&id) {
            b.release(used_permit);
        }
    }

    /// 用户手动测试成功后立刻恢复。
    pub fn force_close(&self, id: i64) {
        self.inner.lock().unwrap().remove(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use InboundKind::{Claude, OpenAi};

    fn cfg() -> CircuitBreakerConfig {
        CircuitBreakerConfig {
            failure_threshold: 3,
            success_threshold: 2,
            timeout: Duration::from_secs(60),
            error_rate_threshold: 0.6,
            min_requests: 100, // 高样本门槛：本组用例只验证连续失败路径
        }
    }
    fn reg(c: CircuitBreakerConfig) -> BreakerRegistry {
        BreakerRegistry::with_configs(c, c)
    }
    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn consecutive_failures_open_then_lazy_half_open_recover() {
        let reg = reg(cfg());
        let now = Instant::now();
        assert!(!reg.record_failure(1, false, now, OpenAi));
        assert!(!reg.record_failure(1, false, now, OpenAi));
        assert!(reg.record_failure(1, false, now, OpenAi));
        assert_eq!(reg.remaining(1, now), secs(60));
        assert!(!reg.allow_request(1, now).allowed);

        // 半开单许可：只放行 1 个探测
        let later = now + secs(61);
        assert_eq!(reg.remaining(1, later), Duration::ZERO);
        let r1 = reg.allow_request(1, later);
        assert!(r1.allowed && r1.used_half_open_permit);
        let r2 = reg.allow_request(1, later);
        assert!(!r2.allowed && !r2.used_half_open_permit);

        // 成功累计 2 次 → 恢复
        assert!(!reg.record_success(1, true, OpenAi));
        let r3 = reg.allow_request(1, later);
        assert!(r3.allowed && r3.used_half_open_permit);
        assert!(reg.record_success(1, true, OpenAi));
        assert!(!reg.allow_request(1, later).used_half_open_permit);
    }

    #[test]
    fn half_open_failure_reopens() {
        let reg = reg(cfg());
        let now = Instant::now();
        for _ in 0..3 {
            reg.record_failure(1, false, now, OpenAi);
        }
        let later = now + secs(61);
        assert!(reg.allow_request(1, later).used_half_open_permit);
        assert!(reg.record_failure(1, true, later, OpenAi));
        assert!(!reg.allow_request(1, later).allowed);
    }

    #[test]
    fn error_rate_trips_open() {
        let reg = reg(CircuitBreakerConfig {
            failure_threshold: 100,
            min_requests: 10,
            ..cfg()
        });
        let now = Instant::now();
        for _ in 0..6 {
            reg.record_failure(1, false, now, OpenAi);
        }
        for _ in 0..4 {
            reg.record_success(1, false, OpenAi);
        }
        assert!(reg.record_failure(1, false, now, OpenAi));
        assert!(!reg.allow_request(1, now).allowed);
    }

    #[test]
    fn neutral_releases_permit_but_does_not_count() {
        let reg = reg(cfg());
        let now = Instant::now();
        for _ in 0..5 {
            reg.record_neutral(1, false);
        }
        assert!(reg.allow_request(1, now).allowed);
        for _ in 0..3 {
            reg.record_failure(1, false, now, OpenAi);
        }
        let later = now + secs(61);
        assert!(reg.allow_request(1, later).allowed);
        assert!(!reg.allow_request(1, later).allowed);
        reg.record_neutral(1, true);
        assert!(reg.allow_request(1, later).allowed);
    }

    #[test]
    fn force_close_resets_open_and_half_open() {
        let reg = reg(cfg());
        let now = Instant::now();
        for _ in 0..3 {
            reg.record_failure(1, false, now, OpenAi);
        }
        reg.force_close(1);
        assert_eq!(reg.remaining(1, now), Duration::ZERO);
        assert!(reg.allow_request(1, now).allowed);
        // 计数也清零了：再失败 2 次还不会跳闸
        assert!(!reg.record_failure(1, false, now, OpenAi));
        assert!(!reg.record_failure(1, false, now, OpenAi));
    }

    /// Claude 接口阈值放宽：8 次才跳闸；OpenAI 接口 4 次就跳闸。
    #[test]
    fn claude_inbound_threshold_looser_than_default() {
        let reg = BreakerRegistry::new();
        let now = Instant::now();
        for _ in 0..3 {
            assert!(!reg.record_failure(1, false, now, OpenAi));
        }
        assert!(reg.record_failure(1, false, now, OpenAi));
        for _ in 0..7 {
            assert!(!reg.record_failure(2, false, now, Claude));
        }
        assert!(reg.record_failure(2, false, now, Claude));
        assert_eq!(reg.remaining(2, now + secs(89)), secs(1));
        assert!(reg.allow_request(2, now + secs(91)).allowed);
    }
}
