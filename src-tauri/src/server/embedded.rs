use axum::{
    body::Body,
    http::{header, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "../dist"]
struct Assets;

pub async fn static_handler(uri: Uri) -> Response {
    // Nunca devolver o index.html (SPA fallback) para rotas de API desconhecidas:
    // o cliente tentaria fazer JSON.parse de HTML. Devolve 404 JSON.
    let raw_path = uri.path();
    if raw_path == "/api" || raw_path.starts_with("/api/") {
        return (
            StatusCode::NOT_FOUND,
            [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
            Body::from("{\"error\":\"Endpoint não encontrado\"}"),
        )
            .into_response();
    }

    let path = raw_path.trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };

    if let Some(content) = Assets::get(path) {
        let mime = mime_guess::from_path(path).first_or_octet_stream();
        return ([(header::CONTENT_TYPE, mime.as_ref())], Body::from(content.data)).into_response();
    }

    // SPA fallback
    match Assets::get("index.html") {
        Some(c) => (
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            Body::from(c.data),
        )
            .into_response(),
        None => (
            StatusCode::NOT_FOUND,
            "App não foi construída. Corre `npm run build` primeiro.",
        )
            .into_response(),
    }
}
