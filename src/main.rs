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
    println!("[startup] Loading environment (.env) if present...");
    dotenv::dotenv().ok();

    // Log key env that affect startup
    let redis_url = std::env::var("ROOMS_REDIS_URL").or_else(|_| std::env::var("REDIS_URL")).ok();
    println!("[startup] ROOMS_LISTEN_ADDR = {:?}", std::env::var("ROOMS_LISTEN_ADDR").ok());
    println!("[startup] Redis URL configured: {}", match &redis_url { Some(u) => u.as_str(), None => "<none>" });

    println!("[startup] Initializing ModelController (and Redis client if configured)...");
    let mc = ModelController::new().await?;
    println!("[startup] ModelController initialized.");

    println!("[startup] Compiling templates from templates/**/*.html ...");
    let tera = match Tera::new("templates/**/*.html") {
        Ok(t) => t,
        Err(e) => {
            eprintln!("[startup] Tera parsing error(s): {}", e);
            ::std::process::exit(1);
        }
    };
    println!("[startup] Templates loaded.");

    println!("[startup] Building Axum router and mounting routes/static...");
    let app = Router::new()
        .route("/", get(index))
        .nest("/rooms", routes_rooms(mc))
        .layer(Extension(tera))
        .nest_service("/static", get_service(ServeDir::new("./static")));
    println!("[startup] Router constructed.");

    // Determine listen address, trimming common mistakes (like quotes/spaces in .env files)
    let addr_env = std::env::var("ROOMS_LISTEN_ADDR").ok();
    let addr = addr_env
        .as_deref()
        .map(|s| s.trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "0.0.0.0:8000".to_string());
    println!("[startup] Resolved listen address: {}", addr);

    // Try to bind to the configured address; on failure, fall back to the default and log
    println!("[startup] Binding TCP listener...");
    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(l) => {
            println!("[startup] Successfully bound to {}", addr);
            l
        }
        Err(e) => {
            eprintln!(
                "[startup] Failed to bind to ROOMS_LISTEN_ADDR='{}' ({}). Falling back to 0.0.0.0:8000",
                addr, e
            );
            tokio::net::TcpListener::bind("0.0.0.0:8000").await.expect("failed to bind fallback address")
        }
    };

    println!("[startup] Starting HTTP server...");
    axum::serve(listener, app).await.expect("server error");
    println!("[startup] Server terminated.");
    Ok(())
}
