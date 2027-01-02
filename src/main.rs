mod assets;
mod auth;
mod config;
mod handlers;
mod state;

use axum::middleware;
use axum::routing::{get, post, put};
use axum::Router;
use std::net::UdpSocket;
use tower_http::cors::{Any, CorsLayer};

/// 取本机局域网地址（不实际发包），仅用于启动时的访问提示
fn lan_ip() -> Option<String> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:80").ok()?;
    Some(s.local_addr().ok()?.ip().to_string())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "ai_hub=info,tower_http=info".into()),
        )
        .init();

    let mut cfg = config::Config::load()?;

    // 无人值守部署：可用环境变量完成首次密码设置，写入 config.toml 后照常启动
    if cfg.auth.setup_required() {
        if let Ok(pw) = std::env::var("AI_HUB_INIT_PASSWORD") {
            cfg.complete_setup(&pw)?;
            println!("  已通过 AI_HUB_INIT_PASSWORD 完成首次密码设置");
        }
    }
    // 运行时覆盖监听地址 / 端口，不写回配置文件
    if let Ok(h) = std::env::var("AI_HUB_HOST") { cfg.server.host = h; }
    if let Ok(p) = std::env::var("AI_HUB_PORT") { cfg.server.port = p.parse()?; }

    let addr = format!("{}:{}", cfg.server.host, cfg.server.port);
    let st = state::AppState::new(cfg);

    // 远程/跨域调用：允许任意来源与自定义头；浏览器访问 WebUI 为同源，Cookie 不受影响
    let cors = CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any);

    let app = Router::new()
        // WebUI：直接访问监听端口即可打开管理台
        .route("/", get(assets::index))
        .route("/login", get(assets::login))
        .route("/setup", get(assets::setup))
        .route("/app.css", get(assets::css))
        .route("/app.js", get(assets::js))
        // OpenAI 兼容统一入口
        .route("/v1/models", get(handlers::list_models))
        .route("/v1/chat/completions", post(handlers::chat_completions))
        // 首次设置 / 登录
        .route("/api/setup", post(auth::setup))
        .route("/api/login", post(auth::login))
        .route("/api/logout", post(auth::logout))
        .route("/api/auth/status", get(auth::status))
        // 管理 API
        .route("/api/health", get(handlers::health))
        .route("/api/auto", get(handlers::get_auto).put(handlers::put_auto))
        .route("/api/auto/reset", post(handlers::reset_auto))
        .route("/api/providers", get(handlers::list_providers).post(handlers::create_provider))
        .route("/api/providers/bulk", post(handlers::bulk_providers))
        .route("/api/providers/reorder", post(handlers::reorder_providers))
        .route("/api/providers/fetch-models", post(handlers::fetch_models))
        .route("/api/providers/:id", put(handlers::update_provider).delete(handlers::delete_provider))
        .route("/api/providers/:id/toggle", post(handlers::toggle_provider))
        .route("/api/providers/:id/test", post(handlers::test_provider))
        .route("/api/providers/:id/models", get(handlers::provider_models))
        .route("/api/stats", get(handlers::stats))
        .route("/api/activity", get(handlers::activity))
        .route("/api/requests/active", get(handlers::active_requests))
        .layer(middleware::from_fn_with_state(st.clone(), auth::guard))
        .layer(cors)
        .with_state(st.clone());

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    let port = listener.local_addr()?.port();
    let display_host = if addr.starts_with("0.0.0.0:") || addr.starts_with("[::]:") { "127.0.0.1" } else { cfg_host(&addr) };
    println!("\n  AI Hub 已启动 · 监听 {}", addr);
    println!("  WebUI    : http://{}:{}/", display_host, port);
    if let Some(ip) = lan_ip() {
        if ip != display_host { println!("  远程访问 : http://{}:{}/", ip, port); }
    }
    let (setup_required, auth_enabled, protect_v1) = {
        let c = st.config.read().await;
        (c.auth.setup_required(), c.auth.enabled(), c.auth.protect_v1)
    };
    if setup_required {
        println!("  ⚠ 首次运行，请在浏览器打开上面地址完成密码设置（/setup）");
    } else if auth_enabled {
        println!("  登录保护: 已启用{}", if protect_v1 { "（含 /v1 入口，需 Bearer token）" } else { "（仅管理台）" });
    }
    println!("  模型列表: http://{}:{}/v1/models", display_host, port);
    println!("  对话接口: http://{}:{}/v1/chat/completions", display_host, port);
    println!("  配置文件: {}\n", config::Config::path().display());
    axum::serve(listener, app).await?;
    Ok(())
}

fn cfg_host(addr: &str) -> &str {
    addr.rsplit_once(':').map(|(h, _)| h).unwrap_or(addr)
}
