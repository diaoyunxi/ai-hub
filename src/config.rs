use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// 默认监听所有网卡，局域网/远程设备可直接访问 WebUI
fn default_host() -> String { "0.0.0.0".into() }
fn default_port() -> u16 { 3000 }
fn default_true() -> bool { true }
fn default_protocol() -> String { "openai".into() }
fn default_timeout() -> u64 { 120 }
fn default_color() -> String { "#6c8cff".into() }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self { host: default_host(), port: default_port() }
    }
}

fn default_session_ttl() -> u64 { 86400 }

pub fn sha256_hex(input: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(input.as_bytes());
    h.finalize().iter().map(|b| format!("{:02x}", *b)).collect()
}

/// 首次设置密码的最低要求：至少 8 位，含字母与数字
pub fn validate_password(p: &str) -> Result<(), String> {
    if p.len() < 8 { return Err("密码至少 8 位".into()); }
    if p.len() > 128 { return Err("密码不能超过 128 位".into()); }
    if !p.chars().any(|c| c.is_ascii_alphabetic()) || !p.chars().any(|c| c.is_ascii_digit()) {
        return Err("密码需同时包含字母与数字".into());
    }
    Ok(())
}

/// 登录密码。首次运行 setup_completed=false 时强制走 WebUI 首次设置向导；
/// 完成后写入 password_sha256 并置 true。手工清空两个密码字段可关闭登录。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AuthConfig {
    /// 明文密码（优先级低于 password_sha256）
    pub password: String,
    /// 密码的 sha256 十六进制摘要，避免配置文件出现明文
    pub password_sha256: String,
    /// 是否连 /v1 统一入口一起保护；远程可访问时默认开启
    #[serde(default = "default_true")]
    pub protect_v1: bool,
    /// 登录会话有效期（秒）
    #[serde(default = "default_session_ttl")]
    pub session_ttl_secs: u64,
    /// 是否已完成首次密码设置
    pub setup_completed: bool,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            password: String::new(), password_sha256: String::new(),
            protect_v1: true, session_ttl_secs: default_session_ttl(),
            setup_completed: false,
        }
    }
}

impl AuthConfig {
    pub fn enabled(&self) -> bool { !self.password.is_empty() || !self.password_sha256.is_empty() }
    pub fn setup_required(&self) -> bool { !self.setup_completed }
    /// 校验输入密码；对 sha256 摘要使用小写十六进制比较
    pub fn verify(&self, input: &str) -> bool {
        if !self.password_sha256.is_empty() {
            return sha256_hex(input).eq_ignore_ascii_case(self.password_sha256.trim());
        }
        !self.password.is_empty() && input == self.password
    }
}

/// 一个 AI 提供商。所有提供商统一按 OpenAI 兼容协议接入。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Provider {
    /// 唯一 id，用于管理接口
    pub id: String,
    /// 前缀名，参与模型别名：@<name>/<原模型名>
    pub name: String,
    /// 展示名（UI 用）
    #[serde(default)]
    pub display_name: String,
    /// 例如 https://dashscope.aliyuncs.com/compatible-mode/v1
    pub base_url: String,
    /// 多个 API Key（同一提供商下按固定顺序优先，可自动跳过受限的 key）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub api_keys: Vec<String>,
    /// 兼容旧版单 key 配置（读取时迁移到 api_keys，不再写出）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub api_key: String,
    /// 该提供商下需要暴露的原始模型名（可含 "/"）
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 预留：目前仅实现 openai 兼容协议
    #[serde(default = "default_protocol")]
    pub protocol: String,
    /// UI 节点强调色
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(default = "default_timeout")]
    pub timeout_secs: u64,
    /// 提供商级默认限流规则（可被模型级覆盖）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<LimitRule>,
    /// 模型级覆盖：key 为原模型名
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub model_limits: HashMap<String, LimitRule>,
}

impl Provider {
    pub fn label(&self) -> &str {
        if self.display_name.is_empty() { &self.name } else { &self.display_name }
    }
    pub fn base(&self) -> &str { self.base_url.trim_end_matches('/') }
    /// 可用的 API Key 列表（去空去重，保持配置顺序）
    pub fn keys(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        let mut it = self.api_keys.iter().map(|s| s.trim()).chain(
            std::iter::once(self.api_key.trim()).filter(|s| !s.is_empty()));
        for k in it.by_ref() {
            if !k.is_empty() && !out.contains(&k) { out.push(k); }
        }
        out
    }
    /// 原模型名 -> 对外暴露名：@qwen/qwen/qwen3.5plus
    pub fn alias(&self, model: &str) -> String { format!("@{}/{}", self.name, model) }
    /// 该模型实际生效的限流规则：模型级覆盖优先，否则用提供商级
    pub fn limit_of(&self, model: &str) -> Option<&LimitRule> {
        self.model_limits.get(model).or(self.limit.as_ref())
    }
    /// 是否为合法前缀名
    pub fn valid_name(s: &str) -> bool {
        !s.is_empty()
            && !s.contains('/')
            && !s.contains('@')
            && s.chars().all(|c| !c.is_whitespace())
    }
}

/// 限流规则（可扩展体系，目前仅支持时间窗口类）
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LimitRule {
    /// 规则类型，预留扩展（token 配额 / 并发等）
    pub kind: String,
    pub enabled: bool,
    /// 时间窗口长度（秒）
    pub window_secs: u64,
    /// 窗口内允许的最大量（按 metric 计）
    pub max_requests: u64,
    /// sliding = 滑动窗口；fixed = 固定整点对齐窗口
    #[serde(default = "default_window_kind")]
    pub window_kind: String,
    /// requests = 按请求次数；tokens = 按响应 total_tokens
    #[serde(default = "default_metric")]
    pub metric: String,
    /// shared = 整体共享一个窗口；per_key = 每个 API Key 各自一个窗口
    #[serde(default = "default_scope")]
    pub scope: String,
}

fn default_window_kind() -> String { "sliding".into() }
fn default_metric() -> String { "requests".into() }
fn default_scope() -> String { "shared".into() }

impl LimitRule {
    pub fn is_time(&self) -> bool { self.kind.is_empty() || self.kind == "time" }
    pub fn is_fixed(&self) -> bool { self.window_kind == "fixed" }
    pub fn by_tokens(&self) -> bool { self.metric == "tokens" }
    pub fn per_key(&self) -> bool { self.scope == "per_key" }
    pub fn active(&self) -> bool { self.enabled && self.is_time() && self.valid() }
    pub fn valid_scope(&self) -> bool { matches!(self.scope.as_str(), "shared" | "per_key") }
    pub fn valid(&self) -> bool {
        self.window_secs >= 1 && self.window_secs <= 86400
            && self.max_requests >= 1 && self.max_requests <= 1_000_000
    }
    /// 一句话摘要，供 UI 展示
    pub fn summary(&self) -> String {
        if !self.active() { return "未启用".into(); }
        format!("{}秒内 {} {} · {}",
            self.window_secs,
            if self.is_fixed() { "固定窗口" } else { "滑动窗口" },
            if self.by_tokens() { format!("最多 {} tokens", self.max_requests) } else { format!("最多 {} 次", self.max_requests) },
            if self.per_key() { "单 Key 分别计" } else { "整体共享" })
    }
}

/// Auto 模型：按顺序链逐个尝试，遇 429 / 5xx / 超时换下一个
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoConfig {
    /// 是否对外暴露虚拟模型 auto
    pub enabled: bool,
    /// None = 未初始化，默认按聚合顺序加入全部模型；Some = 用户拖拽定序后的有序子集
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<String>>,
}

impl Default for AutoConfig {
    fn default() -> Self { Self { enabled: true, order: None } }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    pub server: ServerConfig,
    #[serde(default)]
    pub auth: AuthConfig,
    #[serde(default)]
    pub auto: AutoConfig,
    pub providers: Vec<Provider>,
}

impl Config {
    /// 首次运行时落盘一份带示例的配置
    pub fn bootstrap() -> Self {
        Self {
            server: ServerConfig::default(),
            auth: AuthConfig::default(),
            auto: AutoConfig::default(),
            providers: vec![
                Provider {
                    id: "qwen".into(), name: "qwen".into(), display_name: "通义千问".into(),
                    base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1".into(),
                    api_keys: Vec::new(), api_key: String::new(), models: vec!["qwen/qwen3.5plus".into(), "qwen-plus".into()],
                    enabled: false, protocol: "openai".into(), color: "#7c6cff".into(), timeout_secs: 120,
                    limit: None, model_limits: HashMap::new(),
                },
                Provider {
                    id: "deepseek".into(), name: "deepseek".into(), display_name: "DeepSeek".into(),
                    base_url: "https://api.deepseek.com/v1".into(),
                    api_keys: Vec::new(), api_key: String::new(), models: vec!["deepseek-chat".into(), "deepseek-reasoner".into()],
                    enabled: false, protocol: "openai".into(), color: "#4d8dff".into(), timeout_secs: 120,
                    limit: None, model_limits: HashMap::new(),
                },
                Provider {
                    id: "openai".into(), name: "openai".into(), display_name: "OpenAI".into(),
                    base_url: "https://api.openai.com/v1".into(),
                    api_keys: Vec::new(), api_key: String::new(), models: vec!["gpt-4o".into(), "gpt-4o-mini".into()],
                    enabled: false, protocol: "openai".into(), color: "#38bfa0".into(), timeout_secs: 120,
                    limit: None, model_limits: HashMap::new(),
                },
            ],
        }
    }

    pub fn path() -> PathBuf {
        std::env::var("AI_HUB_CONFIG")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("config.toml"))
    }

    pub fn load() -> anyhow::Result<Self> { Self::load_from(&Self::path()) }

    pub fn load_from(path: &Path) -> anyhow::Result<Self> {
        if !path.exists() {
            let cfg = Self::bootstrap();
            cfg.save_to(path)?;
            tracing::info!("已生成默认配置: {}", path.display());
            return Ok(cfg);
        }
        let text = std::fs::read_to_string(path)?;
        let mut cfg: Config = toml::from_str(&text)?;
        // 兼容旧版单 key 配置：迁移到 api_keys 并清理旧字段
        let migrated = cfg.providers.iter_mut().any(|p| p.api_keys.is_empty() && !p.api_key.trim().is_empty());
        if migrated {
            for p in cfg.providers.iter_mut() {
                if p.api_keys.is_empty() && !p.api_key.trim().is_empty() {
                    p.api_keys = vec![p.api_key.trim().to_string()];
                }
                p.api_key.clear();
            }
        }
        // 旧版本配置已设置密码但没有 setup_completed 字段：视为已完成首次设置
        let auth_migrated = !cfg.auth.setup_completed && cfg.auth.enabled();
        if auth_migrated {
            cfg.auth.setup_completed = true;
        }
        if migrated || auth_migrated { cfg.save_to(path)?; }
        Ok(cfg)
    }

    pub fn save(&self) -> anyhow::Result<()> { self.save_to(&Self::path()) }

    pub fn save_to(&self, path: &Path) -> anyhow::Result<()> {
        let text = toml::to_string_pretty(self)?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() { std::fs::create_dir_all(parent)?; }
        }
        std::fs::write(path, text)?;
        Ok(())
    }

    /// 首次设置：写入 sha256 摘要并落盘，之后所有请求都要求登录
    pub fn complete_setup(&mut self, password: &str) -> anyhow::Result<()> {
        if self.auth.setup_completed { anyhow::bail!("首次设置已完成"); }
        validate_password(password).map_err(anyhow::Error::msg)?;
        self.auth.password_sha256 = sha256_hex(password);
        self.auth.password.clear();
        self.auth.setup_completed = true;
        self.save()?;
        Ok(())
    }

    pub fn find(&self, id: &str) -> Option<&Provider> {
        self.providers.iter().find(|p| p.id == id)
    }

    /// 解析对外模型名 -> (提供商, 原模型名)
    /// 带 @ 前缀：@qwen/qwen/qwen3.5plus -> (qwen, qwen/qwen3.5plus)
    /// 不带前缀：在所有已启用提供商中精确匹配原模型名
    pub fn resolve(&self, model: &str) -> Option<(&Provider, String)> {
        if let Some(rest) = model.strip_prefix('@') {
            let (name, origin) = rest.split_once('/')?;
            let p = self.providers.iter().find(|p| p.enabled && (p.name == name || p.id == name))?;
            return Some((p, origin.to_string()));
        }
        for p in self.providers.iter().filter(|p| p.enabled) {
            if p.models.iter().any(|m| m == model) { return Some((p, model.to_string())); }
        }
        None
    }

    /// 聚合 /v1/models
    pub fn aliases(&self) -> Vec<(String, &Provider)> {
        self.providers.iter().filter(|p| p.enabled).flat_map(|p| {
            p.models.iter().map(move |m| (p.alias(m), p))
        }).collect()
    }

    /// Auto 顺序链：过滤掉已删除/停用的别名，保持用户设定顺序
    pub fn auto_chain(&self) -> Vec<String> {
        let all: Vec<String> = self.aliases().into_iter().map(|(a, _)| a).collect();
        match &self.auto.order {
            None => all,
            Some(order) => order.iter().filter(|a| all.contains(a)).cloned().collect(),
        }
    }
}
