use crate::config::AuthConfig;
use crate::state::AppState;
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

pub const COOKIE_NAME: &str = "aihub_session";

type Sessions = Arc<Mutex<HashMap<String, Instant>>>;

/// 会话表；认证配置统一从 AppState.config 实时读取，首次设置写入后即刻生效
#[derive(Clone)]
pub struct AuthState {
    pub sessions: Sessions,
}

impl AuthState {
    pub fn new() -> Self {
        Self { sessions: Arc::new(Mutex::new(HashMap::new())) }
    }
    fn ttl(secs: u64) -> Duration { Duration::from_secs(secs.max(60)) }

    /// Cookie 与 Authorization: Bearer 二选一，便于浏览器与远程脚本调用
    pub fn extract_token(&self, req: &Request) -> Option<String> {
        let headers = req.headers();
        if let Some(raw) = headers.get(header::COOKIE) {
            if let Ok(s) = raw.to_str() {
                let prefix = format!("{}=", COOKIE_NAME);
                for part in s.split(';').map(str::trim) {
                    if let Some(v) = part.strip_prefix(prefix.as_str()) {
                        if !v.is_empty() { return Some(v.to_string()); }
                    }
                }
            }
        }
        if let Some(raw) = headers.get(header::AUTHORIZATION) {
            if let Ok(s) = raw.to_str() {
                let v = s.strip_prefix("Bearer ").unwrap_or("").trim();
                if !v.is_empty() { return Some(v.to_string()); }
            }
        }
        None
    }

    pub async fn valid(&self, token: &str, secs: u64) -> bool {
        let mut m = self.sessions.lock().await;
        m.retain(|_, t| t.elapsed() < Self::ttl(secs));
        m.contains_key(token)
    }

    pub async fn issue(&self) -> String {
        let token = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
        self.sessions.lock().await.insert(token.clone(), Instant::now());
        token
    }

    pub async fn revoke(&self, token: &str) {
        self.sessions.lock().await.remove(token);
    }
}

/// 反代到 HTTPS 时自动加 Secure；局域网 http 直连则不加，保证能登录
fn is_https(headers: &HeaderMap) -> bool {
    headers.get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.split(',').next().unwrap_or("").trim().eq_ignore_ascii_case("https"))
        .unwrap_or(false)
}

fn session_cookie(token: &str, secs: u64, secure: bool) -> String {
    format!(
        "{}={}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}{}",
        COOKIE_NAME, token, secs.max(60), if secure { "; Secure" } else { "" }
    )
}

fn unauth() -> Response {
    (StatusCode::UNAUTHORIZED, Json(json!({ "error": "未登录或登录已过期，请重新登录" }))).into_response()
}

fn setup_required() -> Response {
    (StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({ "error": "请先完成首次密码设置", "setup_url": "/setup" }))).into_response()
}

/// 全局守卫：首次设置 / 登录保护 / 远程入口
pub async fn guard(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    let (cfg, secs): (AuthConfig, u64) = {
        let c = st.config.read().await;
        (c.auth.clone(), c.auth.session_ttl_secs)
    };

    // 公共入口：设置页、登录页、静态资源、认证接口、健康检查
    let public = matches!(path.as_str(),
        "/setup" | "/login" | "/app.css" | "/app.js" |
        "/api/setup" | "/api/login" | "/api/logout" | "/api/auth/status" | "/api/health");
    if public { return next.run(req).await; }

    // 首次运行：强制引导配置密码，未配置前不开放任何业务接口
    if cfg.setup_required() {
        if path == "/" { return Redirect::temporary("/setup").into_response(); }
        return setup_required();
    }
    if !cfg.enabled() { return next.run(req).await; }
    if path.starts_with("/v1/") && !cfg.protect_v1 { return next.run(req).await; }

    let ok = match st.auth.extract_token(&req) {
        Some(t) => st.auth.valid(&t, secs).await,
        None => false,
    };
    if ok { return next.run(req).await; }

    if path == "/" { return Redirect::temporary("/login").into_response(); }
    unauth()
}

#[derive(Debug, Deserialize)]
pub struct LoginInput { pub password: String }

pub async fn login(
    State(st): State<AppState>, headers: HeaderMap, Json(input): Json<LoginInput>,
) -> Response {
    let (cfg, secs): (AuthConfig, u64) = {
        let c = st.config.read().await;
        (c.auth.clone(), c.auth.session_ttl_secs)
    };
    if cfg.setup_required() {
        return (StatusCode::CONFLICT,
            Json(json!({ "error": "请先完成首次密码设置", "setup_url": "/setup" }))).into_response();
    }
    if !cfg.enabled() {
        return Json(json!({ "ok": true, "auth_enabled": false })).into_response();
    }
    if !cfg.verify(&input.password) {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "密码错误" }))).into_response();
    }
    let token = st.auth.issue().await;
    let cookie = session_cookie(&token, secs, is_https(&headers));
    ([(header::SET_COOKIE, cookie.as_str())],
        Json(json!({ "ok": true, "auth_enabled": true, "token": token }))).into_response()
}

/// 首次运行配置密码：仅允许调用一次，成功后直接签发会话
#[derive(Debug, Deserialize)]
pub struct SetupInput { pub password: String, #[serde(default)] pub confirm_password: String }

pub async fn setup(
    State(st): State<AppState>, headers: HeaderMap, Json(input): Json<SetupInput>,
) -> Response {
    if !input.confirm_password.is_empty() && input.confirm_password != input.password {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "两次输入的密码不一致" }))).into_response();
    }
    let secs = {
        let mut c = st.config.write().await;
        if !c.auth.setup_required() {
            return (StatusCode::CONFLICT, Json(json!({ "error": "首次设置已完成，请直接登录" }))).into_response();
        }
        if let Err(e) = c.complete_setup(&input.password) {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response();
        }
        c.auth.session_ttl_secs
    };
    tracing::info!("首次密码设置完成，已写入配置文件");
    let token = st.auth.issue().await;
    let cookie = session_cookie(&token, secs, is_https(&headers));
    ([(header::SET_COOKIE, cookie.as_str())],
        Json(json!({ "ok": true, "token": token }))).into_response()
}

pub async fn logout(State(st): State<AppState>, req: Request) -> Response {
    if let Some(t) = st.auth.extract_token(&req) { st.auth.revoke(&t).await; }
    let expired = format!("{}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0", COOKIE_NAME);
    ([(header::SET_COOKIE, expired.as_str())], Json(json!({ "ok": true }))).into_response()
}

pub async fn status(State(st): State<AppState>) -> Response {
    let c = st.config.read().await;
    Json(json!({
        "auth_enabled": c.auth.enabled(),
        "protect_v1": c.auth.protect_v1,
        "setup_required": c.auth.setup_required(),
    })).into_response()
}
