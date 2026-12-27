use crate::auth::AuthState;
use crate::config::Config;
use chrono::Local;
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Instant;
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

fn top_items(m: &HashMap<String, u64>, limit: usize) -> Vec<CountItem> {
    let mut v: Vec<CountItem> = m.iter().map(|(k, c)| CountItem { name: k.clone(), count: *c }).collect();
    v.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
    v.truncate(limit);
    v
}

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<RwLock<Config>>,
    pub auth: AuthState,
    pub metrics: Arc<Mutex<Metrics>>,
    pub client: reqwest::Client,
    pub started: Instant,
}

impl AppState {
    pub fn new(config: Config) -> Self {
        let auth = AuthState::new(config.auth.clone());
        Self {
            config: Arc::new(RwLock::new(config)),
            auth,
            metrics: Arc::new(Mutex::new(Metrics::default())),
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
}
