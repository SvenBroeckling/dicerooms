use crate::models::ModelController;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{FromRef, Path, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Redirect};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use futures_util::{SinkExt, StreamExt};
use rand::Rng;
use serde::Deserialize;
use serde_json::json;
use tera::{Context, Tera};

#[derive(Clone, FromRef)]
struct AppState {
    mc: ModelController
}

#[derive(Deserialize)]
struct RollRequest {
    dice: Vec<String>,
}

#[derive(Deserialize)]
struct RoomNameRequest {
    name: String,
}

#[derive(Deserialize)]
struct PlayerNameRequest {
    name: String,
}

pub fn routes_rooms(mc: ModelController) -> Router {
    let app_state = AppState { mc };
    Router::new()
        .route("/", post(create_room))
        .route("/{hash}", get(room))
        .route("/{hash}/rolls", post(post_rolls))
        .route("/{hash}/name", post(post_room_name))
        .route("/{hash}/player", post(post_player_name))
        .route("/{hash}/ws", get(ws_handler))
        .with_state(app_state)
}

async fn room(
    State(app): State<AppState>,
    Extension(tera): Extension<Tera>,
    Path(hash): Path<String>) -> impl IntoResponse {
    let mut context = Context::new();
    context.insert("room_hash", &hash);
    let rendered = tera.render("room.html", &context).unwrap();
    Html(rendered)
}

async fn create_room(
    State(app): State<AppState>) -> impl IntoResponse {
    let room = app.mc.create_room().await.unwrap();
    let hash = room.hash;
    Redirect::to(format!("/rooms/{hash}").as_str())
}

#[axum::debug_handler]
async fn post_rolls(
    Path(hash): Path<String>,
    State(app): State<AppState>,
    Json(payload): Json<RollRequest>,
) -> (StatusCode, Json<serde_json::Value>) {
    // Acquire broadcaster before any blocking/compute to avoid holding non-Send across await
    let tx = app.mc.broadcaster_for(&hash).await;

    // Roll dice server side
    let mut rng = rand::thread_rng();
    let mut results = Vec::new();
    for d in payload.dice.iter() {
        if let Some(stripped) = d.strip_prefix('d') {
            if let Ok(sides) = stripped.parse::<u32>() {
                let roll = if sides > 0 { rng.gen_range(1..=sides) } else { 0 };
                results.push(json!({"die": d, "sides": sides, "roll": roll}));
                continue;
            }
        }
        // Unknown die, skip
    }

    let message = json!({
        "type": "rolls",
        "dice": payload.dice,
        "results": results
    })
    .to_string();

    let _ = tx.send(message);

    (StatusCode::OK, Json(json!({"ok": true})))
}

async fn post_room_name(
    State(mc): State<ModelController>,
    Path(hash): Path<String>,
    Json(payload): Json<RoomNameRequest>,
) -> impl IntoResponse {
    let message = json!({
        "type": "room_name",
        "name": payload.name,
    })
    .to_string();
    let tx = mc.broadcaster_for(&hash).await;
    let _ = tx.send(message);
    (StatusCode::OK, Json(json!({"ok": true})))
}

async fn post_player_name(
    State(mc): State<ModelController>,
    Path(hash): Path<String>,
    Json(payload): Json<PlayerNameRequest>,
) -> impl IntoResponse {
    let message = json!({
        "type": "player_name",
        "name": payload.name,
    })
    .to_string();
    let tx = mc.broadcaster_for(&hash).await;
    let _ = tx.send(message);
    (StatusCode::OK, Json(json!({"ok": true})))
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(mc): State<ModelController>,
    Path(hash): Path<String>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, mc, hash))
}

async fn handle_socket(socket: WebSocket, mc: ModelController, hash: String) {
    let tx = mc.broadcaster_for(&hash).await;
    let mut rx = tx.subscribe();

    let (mut sender, mut receiver) = socket.split();

    // Spawn a task to forward broadcast messages to this websocket
    let forward = tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(msg) => {
                    if sender.send(Message::Text(msg.into())).await.is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });

    // Optionally read incoming messages (we'll just drain and ignore)
    while let Some(msg) = receiver.next().await {
        match msg {
            Ok(Message::Close(_)) => break,
            _ => {}
        }
    }

    // When socket closes, ensure forward task ends
    forward.abort();
}
