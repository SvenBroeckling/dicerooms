use crate::rooms::routes_rooms;
use axum::response::{Html, IntoResponse};
use axum::routing::{get, get_service};
use axum::{Extension, Router};
use dotenv;
use tera::{Context, Tera};
use tower_http::services::ServeDir;

mod rooms;
mod error;
mod models;

use crate::models::ModelController;
pub use error::{Error, Result};

async fn index(Extension(tera): Extension<Tera>) -> impl IntoResponse {
    let context = Context::new();
    let rendered = tera.render("index.html", &context).unwrap();
    Html(rendered)
}

#[tokio::main]
async fn main() -> Result<()> {
    dotenv::dotenv().ok();
    let mc = ModelController::new().await?;
    let tera = match Tera::new("templates/**/*.html") {
        Ok(t) => t,
        Err(e) => {
            println!("Parsing error(s): {}", e);
            ::std::process::exit(1);
        }
    };

    let app = Router::new()
        .route("/", get(index))
        .nest("/rooms", routes_rooms(mc))
        .layer(Extension(tera))
        .nest_service("/static", get_service(ServeDir::new("./static")));


    // Determine listen address, trimming common mistakes (like quotes/spaces in .env files)
    let addr_env = std::env::var("ROOMS_LISTEN_ADDR").ok();
    let addr = addr_env
        .as_deref()
        .map(|s| s.trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "0.0.0.0:8000".to_string());

    // Try to bind to the configured address; on failure, fall back to the default and log
    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!(
                "Failed to bind to ROOMS_LISTEN_ADDR='{}' ({:?}). Falling back to 0.0.0.0:8000",
                addr, e
            );
            tokio::net::TcpListener::bind("0.0.0.0:8000").await.expect("failed to bind fallback address")
        }
    };

    axum::serve(listener, app).await.expect("server error");
    Ok(())
}
