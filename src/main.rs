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


    let addr = dotenv::var("ROOMS_LISTEN_ADDR").unwrap_or("0.0.0.0:8000".to_string());
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
    Ok(())
}
