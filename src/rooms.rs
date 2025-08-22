use crate::models::ModelController;
use axum::extract::{FromRef, Path, State};
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::Router;
use crate::Error;

#[derive(Clone, FromRef)]
struct AppState {
    mc: ModelController
}

pub fn routes_rooms(mc: ModelController) -> Router {
    let app_state = AppState { mc };
    Router::new()
        .route("/", post(create_room))
        .route("/{hash}", get(room))
        .with_state(app_state)

}
async fn room(
    State(mc): State<ModelController>,
    Path(hash): Path<String>) -> impl IntoResponse {
    Html(format!("Hello <b>{hash}</b>"))
}

async fn create_room(
    State(mc): State<ModelController>,
    Path(hash): Path<String>) -> impl IntoResponse {

    let room = mc.create_room().await.unwrap();
    Html(format!("Hello <b>{hash}</b>"))
}
