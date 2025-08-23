use crate::models::{DiceRoll, ModelController, PlayerInfo};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{FromRef, Path, Query, State};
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
    player_id: Option<String>,
    #[serde(default)]
    exploding: bool,
}

#[derive(Deserialize)]
struct RoomNameRequest {
    name: String,
}

#[derive(Deserialize)]
struct PlayerNameRequest {
    id: String,
    name: String,
    color: Option<String>,
}

pub fn routes_rooms(mc: ModelController) -> Router {
    let app_state = AppState { mc };
    Router::new()
        .route("/", post(create_room))
        .route("/{hash}", get(room))
        .route("/{hash}/rolls", post(post_rolls))
        .route("/{hash}/name", post(post_room_name))
        .route("/{hash}/player", post(post_player))
        .route("/{hash}/ws", get(ws_handler))
        .with_state(app_state)
}

async fn room(
    State(app): State<AppState>,
    Extension(tera): Extension<Tera>,
    Path(hash): Path<String>) -> impl IntoResponse {

    let room = app.mc.get_room(hash.as_str()).await;
    if room.is_none() {
        return Redirect::to("/").into_response()
    }

    let mut context = Context::new();
    context.insert("room_hash", &hash);
    let rendered = tera.render("room.html", &context).unwrap();
    Html(rendered).into_response()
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

    let (results, dice_copy, player_copy, exploding_copy) = {
        let mut rng = rand::thread_rng();
        let mut results = Vec::new();
        for d in payload.dice.iter() {
            if let Some(stripped) = d.strip_prefix('d') {
                if let Ok(sides) = stripped.parse::<u32>() {
                    let mut total: u32 = 0;
                    let mut parts: Vec<u32> = Vec::new();
                    let mut exploded_any = false;
                    if sides > 0 {
                        loop {
                            let r = rng.gen_range(1..=sides);
                            total += r;
                            parts.push(r);
                            if payload.exploding && r == sides {
                                exploded_any = true;
                                continue; // roll again
                            }
                            break;
                        }
                    }
                    results.push(json!({
                        "die": d,
                        "sides": sides,
                        "roll": total,
                        "exploded": exploded_any,
                        "parts": parts,
                    }));
                    continue;
                }
            }
            // Unknown die, skip
        }
        (results, payload.dice.clone(), payload.player_id.clone(), payload.exploding)
    };

    app.mc
        .add_dice_roll(&hash, DiceRoll { player_id: player_copy.clone(), dice: dice_copy.clone(), results: results.clone(), exploding: Some(exploding_copy) })
        .await;

    let message = json!({
        "type": "rolls",
        "player_id": player_copy,
        "dice": dice_copy,
        "results": results,
        "exploding": exploding_copy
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
    mc.set_room_name(&hash, payload.name.clone()).await;
    let message = json!({
        "type": "room_name",
        "name": payload.name,
    })
    .to_string();
    let tx = mc.broadcaster_for(&hash).await;
    let _ = tx.send(message);
    (StatusCode::OK, Json(json!({"ok": true})))
}

async fn post_player(
    State(mc): State<ModelController>,
    Path(hash): Path<String>,
    Json(payload): Json<PlayerNameRequest>,
) -> impl IntoResponse {
    let color = payload.color.unwrap_or_else(|| random_color());
    mc.add_or_update_player(&hash, payload.id.clone(), payload.name.clone(), color.clone()).await;

    let message = json!({
        "type": "player_name",
        "id": payload.id,
        "name": payload.name,
        "color": color,
    })
    .to_string();
    let tx = mc.broadcaster_for(&hash).await;
    let _ = tx.send(message);
    (StatusCode::OK, Json(json!({"ok": true})))
}

fn random_color() -> String {
    // Pastel-ish random color
    let mut rng = rand::thread_rng();
    let r: u8 = rng.gen_range(64..=224);
    let g: u8 = rng.gen_range(64..=224);
    let b: u8 = rng.gen_range(64..=224);
    format!("#{:02x}{:02x}{:02x}", r, g, b)
}

fn random_name() -> String {
    const ADJ: &[&str] = &["brave","clever","mighty","swift","silent","happy","lucky","fierce","gentle","curious","bold","witty","calm","bright","wild"];
    const NOUN: &[&str] = &["fox","bear","wolf","eagle","lion","tiger","otter","panda","hawk","owl","cat","dog","whale","shark","dragon"]; 
    let mut rng = rand::thread_rng();
    let a = ADJ[rng.gen_range(0..ADJ.len())];
    let n = NOUN[rng.gen_range(0..NOUN.len())];
    format!("{} {}", a, n)
}

#[derive(Deserialize)]
struct WsParams {
    pid: Option<String>,
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(mc): State<ModelController>,
    Path(hash): Path<String>,
    Query(params): Query<WsParams>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, mc, hash, params.pid))
}

async fn handle_socket(socket: WebSocket, mc: ModelController, hash: String, pid: Option<String>) {
    let tx = mc.broadcaster_for(&hash).await;
    let mut rx = tx.subscribe();

    let (mut sender, mut receiver) = socket.split();

    let player_id = pid.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());

    let mut you_name;
    let mut you_color;
    {
        let existing = mc.players(&hash).await;
        if let Some(found) = existing.into_iter().find(|p| p.id == player_id) {
            you_name = found.name;
            you_color = found.color;
        } else {
            you_name = random_name();
            you_color = random_color();
            mc.add_or_update_player(&hash, player_id.clone(), you_name.clone(), you_color.clone()).await;
            let join_msg = json!({ "type": "player_name", "id": player_id.clone(), "name": you_name.clone(), "color": you_color.clone() }).to_string();
            let _ = tx.send(join_msg);
        }
    }

    let conn_id = uuid::Uuid::new_v4().to_string();
    mc.add_connection(&hash, conn_id.clone(), player_id.clone()).await;

    let _ = tx.send(json!({"type":"presence","id": player_id.clone(), "online": true}).to_string());

    let players: Vec<PlayerInfo> = mc.players(&hash).await;
    let rolls = mc.dice_rolls(&hash).await;
    let room_name = mc.room_name(&hash).await;
    let initial = serde_json::json!({
        "type": "initial_state",
        "room_name": room_name,
        "players": players,
        "rolls": rolls,
        "you": {"id": player_id.clone(), "name": you_name, "color": you_color},
    })
    .to_string();
    let _ = sender.send(Message::Text(initial.into())).await;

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

    while let Some(msg) = receiver.next().await {
        match msg {
            Ok(Message::Close(_)) => break,
            _ => {}
        }
    }

    mc.remove_connection(&hash, &conn_id).await;
    let tx2 = mc.broadcaster_for(&hash).await;
    let _ = tx2.send(json!({"type":"presence","id": player_id, "online": false}).to_string());

    forward.abort();
}
