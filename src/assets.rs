use axum::http::header;
use axum::response::{IntoResponse, Response};

fn asset(content_type: &'static str, body: &'static str) -> Response {
    ([(header::CONTENT_TYPE, content_type), (header::CACHE_CONTROL, "no-cache")], body).into_response()
}

pub async fn index() -> Response {
    asset("text/html; charset=utf-8", include_str!("../assets/index.html"))
}

pub async fn css() -> Response {
    asset("text/css; charset=utf-8", include_str!("../assets/app.css"))
}

pub async fn js() -> Response {
    asset("application/javascript; charset=utf-8", include_str!("../assets/app.js"))
}

pub async fn login() -> Response {
    asset("text/html; charset=utf-8", include_str!("../assets/login.html"))
}

pub async fn setup() -> Response {
    asset("text/html; charset=utf-8", include_str!("../assets/setup.html"))
}
