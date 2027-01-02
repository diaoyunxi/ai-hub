use crate::auth::AuthState;
use crate::config::{Config, LimitRule};
use serde::Deserialize;
use chrono::Local;
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, RwLock};

#[derive(Debug, Clone, Serialize)]
pub struct Activity {
    pub id: String,
    pub time: String,
    pub provider: String,
    pub model: String,
    pub status: u16,
    pub ok: bool,
    pub latency_ms: u64,
    pub stream: bool,
    pub direction: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SeriesPoint {
    pub minute: String,
    pub total: u64,
    pub success: u64,
    pub failed: u64,
}

#[derive(Debug, Default)]
pub struct Metrics {
    pub total: u64,
    pub success: u64,
    pub failed: u64,
    pub latency_sum: u64,
    pub latency_n: u64,
    pub by_provider: HashMap<String, u64>,
    pub by_model: HashMap<String, u64>,
    pub series: VecDeque<SeriesPoint>,
    pub activity: VecDeque<Activity>,
}

#[derive(Debug, Serialize)]
pub struct StatsView {
    pub total: u64,
    pub success: u64,
    pub failed: u64,
    pub avg_latency_ms: u64,
    pub uptime_secs: u64,
    pub providers_enabled: usize,
    pub models_total: usize,
    pub series: Vec<SeriesPoint>,
    pub by_provider: Vec<CountItem>,
    pub by_model: Vec<CountItem>,
}

#[derive(Debug, Serialize)]
pub struct CountItem { pub name: String, pub count: u64 }

// ---------------------------------------------------------------- 活动请求与阶段

/// 一次请求的四个真实阶段
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase { Gateway, Upstream, Response, Writeback }

impl Phase {
    pub const ALL: [Phase; 4] = [Phase::Gateway, Phase::Upstream, Phase::Response, Phase::Writeback];
    pub fn index(self) -> usize {
        match self { Phase::Gateway => 0, Phase::Upstream => 1, Phase::Response => 2, Phase::Writeback => 3 }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ActiveView {
    pub id: String,
    pub provider: String,
    /// 对外别名
    pub model: String,
    /// 原模型名
    pub origin_model: String,
    pub phase: Phase,
    /// 当前阶段已历时（ms）
    pub phase_ms: u64,
    /// 请求已历时（ms）
    pub total_ms: u64,
    /// 已完成各阶段的实际耗时（ms），用于前端按真实耗时校正末段
    pub durations_ms: [u64; 4],
    pub stream: bool,
    pub failed: bool,
    /// 正常完成（前端据此淡出而非变红）
    pub done: bool,
}

#[derive(Debug)]
pub struct ActiveRequest {
    pub id: String,
    pub provider: String,
    pub model: String,
    pub origin_model: String,
    pub phase: Phase,
    pub phase_started: Instant,
    pub started: Instant,
    pub stream: bool,
    pub failed: bool,
    pub done: bool,
    pub done_at: Option<Instant>,
    pub durations_ms: [u64; 4],
}

#[derive(Debug)]
pub struct ActiveTracker {
    pub requests: HashMap<String, ActiveRequest>,
    /// 各阶段历史平均耗时（ms），作为进行中阶段的分母
    pub avg_ms: [f64; 4],
    pub samples: [u64; 4],
}

impl Default for ActiveTracker {
    fn default() -> Self {
        Self {
            requests: HashMap::new(),
            avg_ms: [300.0, 1200.0, 700.0, 250.0],
            samples: [0; 4],
        }
    }
}


fn top_items(m: &HashMap<String, u64>, limit: usize) -> Vec<CountItem> {
    let mut v: Vec<CountItem> = m.iter().map(|(k, c)| CountItem { name: k.clone(), count: *c }).collect();
    v.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
    v.truncate(limit);
    v
}

#[derive(Debug, Clone, Serialize)]
pub struct AutoLast {
    pub ok: bool,
    pub status: u16,
    pub at: String,
    pub reason: String,
}

#[derive(Debug, Default)]
pub struct AutoRuntime {
    /// 别名 -> 冷却到期时刻
    pub cooldown: HashMap<String, Instant>,
    /// 别名 -> 被 auto 成功选中的累计次数
    pub hits: HashMap<String, u64>,
    /// 别名 -> 最近一次尝试结果
    pub last: HashMap<String, AutoLast>,
}

// ---------------------------------------------------------------- 限流计数（落盘）

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LimitEvent {
    pub ts: i64,
    /// requests 维度恒为 1；tokens 维度为响应的 total_tokens
    pub cost: u64,
    /// token 维度下等待响应回填
    pub settled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LimitEntry { pub events: Vec<LimitEvent> }

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LimitStore { pub entries: HashMap<String, LimitEntry> }

#[derive(Debug, Clone, Serialize)]
pub struct LimitView {
    pub enabled: bool,
    pub used: u64,
    pub max: u64,
    pub remaining: u64,
    pub reset_secs: u64,
    pub summary: String,
}

impl Default for LimitView {
    fn default() -> Self {
        Self { enabled:false, used:0, max:0, remaining:0, reset_secs:0, summary:"未配置".into() }
    }
}

/// 未配置限流规则时，上游 429 的内置兜底冷却（非可配置项）
pub const FALLBACK_COOLDOWN_SECS: u64 = 60;

fn now_ts() -> i64 { chrono::Utc::now().timestamp() }

/// 返回 (已用量, 窗口重置剩余秒数)
fn window_used(events: &mut Vec<LimitEvent>, rule: &LimitRule) -> (u64, u64) {
    let now = now_ts();
    let w = rule.window_secs.max(1) as i64;
    let reset = if rule.is_fixed() {
        let start = (now / w) * w;
        events.retain(|e| e.ts >= start);
        (start + w - now).max(0) as u64
    } else {
        events.retain(|e| e.ts > now - w);
        events.iter().map(|e| e.ts + w - now).filter(|&r| r > 0).min().unwrap_or(0).max(0) as u64
    };
    (events.iter().map(|e| e.cost).sum(), reset)
}

fn limit_path() -> std::path::PathBuf {
    let cfg = Config::path();
    cfg.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(std::path::Path::new("."))
        .join("ai-hub-limits.json")
}

#[derive(Debug, Default)]
pub struct KeyRuntime {
    /// 提供商 id -> 当前记住使用的 key 指纹
    pub current: HashMap<String, String>,
    /// "<别名>#<key 指纹>" -> 冷却到期时刻
    pub cooldown: HashMap<String, Instant>,
}

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<RwLock<Config>>,
    pub auth: AuthState,
    pub metrics: Arc<Mutex<Metrics>>,
    pub active: Arc<Mutex<ActiveTracker>>,
    pub auto: Arc<Mutex<AutoRuntime>>,
    pub limits: Arc<Mutex<LimitStore>>,
    pub keys: Arc<Mutex<KeyRuntime>>,
    pub client: reqwest::Client,
    pub started: Instant,
}

impl AppState {
    pub fn new(config: Config) -> Self {
        Self {
            config: Arc::new(RwLock::new(config)),
            auth: AuthState::new(),
            metrics: Arc::new(Mutex::new(Metrics::default())),
            active: Arc::new(Mutex::new(ActiveTracker::default())),
            auto: Arc::new(Mutex::new(AutoRuntime::default())),
            limits: Arc::new(Mutex::new(load_limit_store())),
            keys: Arc::new(Mutex::new(KeyRuntime::default())),
            client: reqwest::Client::builder()
                .connect_timeout(std::time::Duration::from_secs(10))
                .build()
                .expect("http client"),
            started: Instant::now(),
        }
    }

    pub async fn record(&self, provider: &str, model: &str, status: u16, ok: bool, latency_ms: u64, stream: bool) {
        let mut m = self.metrics.lock().await;
        m.total += 1;
        if ok { m.success += 1 } else { m.failed += 1 }
        m.latency_sum += latency_ms;
        m.latency_n += 1;
        *m.by_provider.entry(provider.to_string()).or_default() += 1;
        *m.by_model.entry(model.to_string()).or_default() += 1;

        let minute = Local::now().format("%H:%M").to_string();
        match m.series.back_mut() {
            Some(p) if p.minute == minute => {
                p.total += 1;
                if ok { p.success += 1 } else { p.failed += 1 }
            }
            _ => {
                m.series.push_back(SeriesPoint {
                    minute, total: 1,
                    success: u64::from(ok), failed: u64::from(!ok),
                });
                while m.series.len() > 60 { m.series.pop_front(); }
            }
        }

        m.activity.push_front(Activity {
            id: uuid::Uuid::new_v4().to_string()[..8].to_string(),
            time: Local::now().format("%H:%M:%S").to_string(),
            provider: provider.to_string(),
            model: model.to_string(),
            status, ok, latency_ms, stream,
            direction: "request".into(),
        });
        while m.activity.len() > 60 { m.activity.pop_back(); }
    }

    pub async fn stats(&self) -> StatsView {
        let m = self.metrics.lock().await;
        let cfg = self.config.read().await;
        let enabled = cfg.providers.iter().filter(|p| p.enabled).count();
        let models = cfg.aliases().len();
        StatsView {
            total: m.total,
            success: m.success,
            failed: m.failed,
            avg_latency_ms: if m.latency_n == 0 { 0 } else { m.latency_sum / m.latency_n },
            uptime_secs: self.started.elapsed().as_secs(),
            providers_enabled: enabled,
            models_total: models,
            series: m.series.iter().cloned().collect(),
            by_provider: top_items(&m.by_provider, 8),
            by_model: top_items(&m.by_model, 8),
        }
    }

    pub async fn activities(&self, limit: usize) -> Vec<Activity> {
        self.metrics.lock().await.activity.iter().take(limit).cloned().collect()
    }

    /// 请求进入网关，创建一条活动记录（阶段：gateway）
    pub async fn begin_request(&self, provider: &str, model: &str, origin: &str, stream: bool) -> String {
        let id = uuid::Uuid::new_v4().simple().to_string();
        let now = Instant::now();
        self.active.lock().await.requests.insert(id.clone(), ActiveRequest {
            id: id.clone(), provider: provider.into(), model: model.into(),
            origin_model: origin.into(), phase: Phase::Gateway,
            phase_started: now, started: now, stream,
            failed: false, done: false, done_at: None, durations_ms: [0; 4],
        });
        id
    }

    /// 切换到下一阶段：结算上一阶段真实耗时并更新历史平均
    pub async fn set_phase(&self, id: &str, next: Phase) {
        let mut t = self.active.lock().await;
        // 先结束对 requests 的可变借用，再更新统计字段，避免冲突借用
        let changed = match t.requests.get_mut(id) {
            Some(r) if r.phase != next => {
                let i = r.phase.index();
                let d = r.phase_started.elapsed().as_millis() as u64;
                r.durations_ms[i] = d;
                r.phase = next;
                r.phase_started = Instant::now();
                Some((i, d as f64))
            }
            _ => None,
        };
        if let Some((i, dv)) = changed {
            if t.samples[i] == 0 { t.avg_ms[i] = dv.clamp(80.0, 60_000.0); }
            else { t.avg_ms[i] = (t.avg_ms[i] * 0.8 + dv * 0.2).clamp(80.0, 60_000.0); }
            t.samples[i] += 1;
        }
    }

    /// 请求失败：保留一小段时间让前端能看到球变红淡出
    pub async fn fail_request(&self, id: &str) {
        let mut t = self.active.lock().await;
        if let Some(r) = t.requests.get_mut(id) {
            r.failed = true;
            r.done_at = Some(Instant::now());
        }
    }

    /// 正常完成：短暂保留 writeback 状态供前端淡出
    pub async fn finish_request(&self, id: &str) {
        let mut t = self.active.lock().await;
        let changed = match t.requests.get_mut(id) {
            Some(r) => {
                let i = r.phase.index();
                let d = r.phase_started.elapsed().as_millis() as u64;
                r.durations_ms[i] = d;
                r.done = true;
                r.done_at = Some(Instant::now());
                Some((i, d as f64))
            }
            None => None,
        };
        if let Some((i, dv)) = changed {
            if t.samples[i] == 0 { t.avg_ms[i] = dv.clamp(80.0, 60_000.0); }
            else { t.avg_ms[i] = (t.avg_ms[i] * 0.8 + dv * 0.2).clamp(80.0, 60_000.0); }
            t.samples[i] += 1;
        }
    }

    /// 活动请求快照；顺带清理失效记录
    pub async fn active_snapshot(&self) -> (Vec<ActiveView>, [f64; 4]) {
        let mut t = self.active.lock().await;
        t.requests.retain(|_, r| {
            if let Some(at) = r.done_at {
                // 失败记录保留 2.5s 供前端变红淡出；正常完成保留 400ms
                return at.elapsed() < if r.failed { Duration::from_millis(2500) } else { Duration::from_millis(400) };
            }
            r.started.elapsed() < Duration::from_secs(600)
        });
        let views = t.requests.values().map(|r| ActiveView {
            id: r.id.clone(), provider: r.provider.clone(), model: r.model.clone(),
            origin_model: r.origin_model.clone(), phase: r.phase,
            phase_ms: r.phase_started.elapsed().as_millis() as u64,
            total_ms: r.started.elapsed().as_millis() as u64,
            durations_ms: r.durations_ms, stream: r.stream,
            failed: r.failed, done: r.done,
        }).collect();
        (views, t.avg_ms)
    }

    // ---------------------------------------------------------------- Auto 运行时

    /// 把活动请求绑定到实际命中的提供商 / 模型（auto 首次尝试时占位为 auto）
    pub async fn bind_request(&self, id: &str, provider: &str, model: &str, origin: &str) {
        let mut t = self.active.lock().await;
        if let Some(r) = t.requests.get_mut(id) {
            r.provider = provider.into(); r.model = model.into(); r.origin_model = origin.into();
        }
    }

    /// 当前仍在冷却的别名（顺带清理过期项）
    pub async fn auto_cooldowns(&self) -> HashMap<String, u64> {
        let mut a = self.auto.lock().await;
        a.cooldown.retain(|_, until| *until > Instant::now());
        a.cooldown.iter().map(|(k, until)| (k.clone(), until.duration_since(Instant::now()).as_secs() + 1)).collect()
    }

    /// 记录一次尝试结果；retryable=true 时进入冷却
    pub async fn auto_attempt(&self, alias: &str, status: u16, ok: bool, reason: &str, cooldown_secs: u64, retryable: bool) {
        let mut a = self.auto.lock().await;
        a.last.insert(alias.into(), AutoLast {
            ok, status, at: Local::now().format("%H:%M:%S").to_string(), reason: reason.into(),
        });
        if ok { *a.hits.entry(alias.into()).or_default() += 1; a.cooldown.remove(alias); }
        else if retryable {
            a.cooldown.insert(alias.into(), Instant::now() + Duration::from_secs(cooldown_secs));
        }
    }

    /// 清空全部冷却
    pub async fn auto_reset_cooldown(&self) {
        self.auto.lock().await.cooldown.clear();
        self.keys.lock().await.cooldown.clear();
    }

    pub async fn auto_view(&self) -> (HashMap<String, u64>, HashMap<String, AutoLast>, HashMap<String, u64>) {
        let a = self.auto.lock().await;
        (a.hits.clone(), a.last.clone(),
         a.cooldown.iter().filter(|(_, t)| **t > Instant::now())
          .map(|(k, until)| (k.clone(), until.duration_since(Instant::now()).as_secs() + 1)).collect())
    }

    // ---------------------------------------------------------------- 限流

    /// 查询某别名的窗口用量与剩余配额，顺带清理过期事件
    pub async fn limit_status(&self, alias: &str, rule: Option<&LimitRule>) -> LimitView {
        let rule = match rule { Some(r) if r.active() => r, _ => return LimitView::default() };
        let mut store = self.limits.lock().await;
        let entry = store.entries.entry(alias.to_string()).or_default();
        let (used, reset) = window_used(&mut entry.events, rule);
        let max = rule.max_requests;
        save_limit_store(&*store);
        LimitView {
            enabled: true, used, max, remaining: max.saturating_sub(used), reset_secs: reset,
            summary: rule.summary(),
        }
    }

    /// 预判 + 占位：返回 (是否超限, 视图)。未超限时立即记一次事件并落盘
    pub async fn limit_reserve(&self, alias: &str, rule: Option<&LimitRule>) -> (bool, LimitView) {
        let rule = match rule { Some(r) if r.active() => r, _ => return (false, LimitView::default()) };
        let mut store = self.limits.lock().await;
        let entry = store.entries.entry(alias.to_string()).or_default();
        let (used, reset) = window_used(&mut entry.events, rule);
        let max = rule.max_requests;
        let exceeded = used >= max;
        if !exceeded {
            entry.events.push(LimitEvent { ts: now_ts(), cost: if rule.by_tokens() { 0 } else { 1 }, settled: !rule.by_tokens() });
            save_limit_store(&*store);
        }
        (exceeded, LimitView {
            enabled: true, used: if exceeded { used } else { used + if rule.by_tokens() { 0 } else { 1 } },
            max, remaining: max.saturating_sub(used).saturating_sub(if exceeded { 0 } else { if rule.by_tokens() { 0 } else { 1 } }),
            reset_secs: reset, summary: rule.summary(),
        })
    }

    /// token 维度：响应到达后回填最近一次未结算事件的用量
    pub async fn limit_settle_tokens(&self, alias: &str, tokens: u64) {
        let mut store = self.limits.lock().await;
        let changed = match store.entries.get_mut(alias) {
            Some(e) => match e.events.iter_mut().rev().find(|x| !x.settled) {
                Some(ev) => { ev.cost = tokens; ev.settled = true; true }
                None => false,
            },
            None => false,
        };
        if changed { save_limit_store(&*store); }
    }

    /// 批量查询所有别名的限流视图
    pub async fn limit_view_all(&self, items: &[(String, Option<LimitRule>)]) -> HashMap<String, LimitView> {
        let mut store = self.limits.lock().await;
        let mut out = HashMap::new();
        for (alias, rule) in items {
            match rule {
                Some(r) if r.active() => {
                    let entry = store.entries.entry(alias.clone()).or_default();
                    let (used, reset) = window_used(&mut entry.events, r);
                    let max = r.max_requests;
                    out.insert(alias.clone(), LimitView {
                        enabled: true, used, max, remaining: max.saturating_sub(used),
                        reset_secs: reset, summary: r.summary(),
                    });
                }
                _ => { out.insert(alias.clone(), LimitView::default()); }
            }
        }
        save_limit_store(&*store);
        out
    }

    // ---------------------------------------------------------------- 单 Key 状态

    pub async fn key_current(&self, pid: &str) -> Option<String> {
        self.keys.lock().await.current.get(pid).cloned()
    }
    pub async fn key_set_current(&self, pid: &str, fingerprint: &str) {
        self.keys.lock().await.current.insert(pid.to_string(), fingerprint.to_string());
    }
    /// 返回仍在冷却的 "<别名>#<指纹>" -> 剩余秒数，顺带清理过期项
    pub async fn key_cooldowns(&self) -> HashMap<String, u64> {
        let mut k = self.keys.lock().await;
        k.cooldown.retain(|_, t| *t > Instant::now());
        k.cooldown.iter().map(|(x, until)| (x.clone(), until.duration_since(Instant::now()).as_secs() + 1)).collect()
    }
    pub async fn key_cool(&self, token: &str, secs: u64) {
        self.keys.lock().await.cooldown.insert(token.to_string(), Instant::now() + Duration::from_secs(secs.max(1)));
    }
}

fn load_limit_store() -> LimitStore {
    let path = limit_path();
    if !path.exists() { return LimitStore::default(); }
    std::fs::read_to_string(&path).ok()
        .and_then(|t| serde_json::from_str::<LimitStore>(&t).ok())
        .unwrap_or_default()
}

fn save_limit_store(store: &LimitStore) {
    if let Ok(text) = serde_json::to_string(store) { let _ = std::fs::write(limit_path(), text); }
}
