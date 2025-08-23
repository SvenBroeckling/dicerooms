use crate::Error;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex};
use uuid::Uuid;

#[derive(Clone, Debug, Serialize)]
pub struct Room {
    pub hash: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct DiceRoll {
    pub player_id: Option<String>,
    pub dice: Vec<String>,
    pub results: Vec<serde_json::Value>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlayerInfo {
    pub id: String,
    pub name: String,
    pub color: String,
    pub online: bool,
}

#[derive(Default)]
struct RoomState {
    connections: HashSet<String>,
    conn_to_player: HashMap<String, String>,
    online_players: HashSet<String>,
    players: HashMap<String, PlayerInfo>, // id -> PlayerInfo
    rolls: Vec<DiceRoll>,
    room_name: Option<String>,
}

#[derive(Clone)]
pub struct ModelController {
    room_store: Arc<Mutex<Vec<Option<Room>>>>,
    broadcasters: Arc<Mutex<HashMap<String, broadcast::Sender<String>>>>,
    state: Arc<Mutex<HashMap<String, RoomState>>>,
}

impl ModelController {
    pub async fn new() -> Result<Self, crate::Error> {
        Ok(Self {
            room_store: Arc::default(),
            broadcasters: Arc::default(),
            state: Arc::default(),
        })
    }
}

impl ModelController {
    pub async fn create_room(&self) -> Result<Room, Error> {
        let mut store = self.room_store.lock().await;
        let hash = Uuid::new_v4().to_string();
        let room = Room { hash: hash.clone() };
        store.push(Some(room.clone()));
        // initialize broadcaster for the room
        let mut map = self.broadcasters.lock().await;
        map.entry(hash.clone()).or_insert_with(|| broadcast::channel::<String>(100).0);
        // initialize room state
        let mut state = self.state.lock().await;
        state.entry(hash).or_insert_with(RoomState::default);
        Ok(room)
    }

    pub async fn list_rooms(&self) -> Result<Vec<Room>, Error> {
        let store = self.room_store.lock().await;
        let rooms = store.iter().filter_map(|t| t.clone()).collect();
        Ok(rooms)
    }

    pub async fn get_room(&self, hash: &str) -> Option<Room> {
        let store = self.room_store.lock().await;
        store.iter()
            .filter_map(|r| r.clone())
            .find(|r| r.hash == hash)
    }

    pub async fn delete_room(&self, hash: String) -> Result<Room, Error> {
        let mut store = self.room_store.lock().await;
        let room = store
            .iter()
            .position(|r| matches!(r, Some(room) if room.hash == hash))
            .map(|i| store.get_mut(i).and_then(|r| r.take()))
            .flatten()
            .ok_or(Error::RoomInvalid)?;
        // remove broadcaster
        let mut map = self.broadcasters.lock().await;
        map.remove(&room.hash);
        // remove state
        let mut state = self.state.lock().await;
        state.remove(&room.hash);
        Ok(room)
    }

    pub async fn broadcaster_for(&self, hash: &str) -> broadcast::Sender<String> {
        let mut map = self.broadcasters.lock().await;
        map.entry(hash.to_string())
            .or_insert_with(|| broadcast::channel::<String>(100).0)
            .clone()
    }

    // Connected player tracking: map connection -> player and track online set
    pub async fn add_connection(&self, hash: &str, conn_id: String, player_id: String) {
        let mut state = self.state.lock().await;
        let room = state.entry(hash.to_string()).or_insert_with(RoomState::default);
        room.connections.insert(conn_id.clone());
        room.conn_to_player.insert(conn_id.clone(), player_id.clone());
        // mark player online
        room.online_players.insert(player_id.clone());
        // update stored PlayerInfo.online if exists
        if let Some(info) = room.players.get_mut(&player_id) {
            info.online = true;
        }
    }

    pub async fn remove_connection(&self, hash: &str, conn_id: &str) {
        let mut state = self.state.lock().await;
        if let Some(room) = state.get_mut(hash) {
            room.connections.remove(conn_id);
            if let Some(pid) = room.conn_to_player.remove(conn_id) {
                // Check if any other connections for this player remain
                let still_online = room.conn_to_player.values().any(|p| p == &pid);
                if !still_online {
                    room.online_players.remove(&pid);
                    if let Some(info) = room.players.get_mut(&pid) {
                        info.online = false;
                    }
                }
            }
        }
    }

    pub async fn set_room_name(&self, hash: &str, name: String) {
        let mut state = self.state.lock().await;
        let room = state.entry(hash.to_string()).or_insert_with(RoomState::default);
        room.room_name = Some(name);
    }

    pub async fn room_name(&self, hash: &str) -> Option<String> {
        let state = self.state.lock().await;
        state.get(hash).and_then(|r| r.room_name.clone())
    }

    pub async fn add_or_update_player(&self, hash: &str, id: String, name: String, color: String) {
        let mut state = self.state.lock().await;
        let room = state.entry(hash.to_string()).or_insert_with(RoomState::default);
        let online = room.online_players.contains(&id);
        let info = PlayerInfo { id: id.clone(), name, color, online };
        room.players.insert(id, info);
    }

    pub async fn players(&self, hash: &str) -> Vec<PlayerInfo> {
        let state = self.state.lock().await;
        if let Some(r) = state.get(hash) {
            let mut v: Vec<PlayerInfo> = Vec::with_capacity(r.players.len());
            for (id, info) in r.players.iter() {
                let mut copy = info.clone();
                copy.online = r.online_players.contains(id);
                v.push(copy);
            }
            v
        } else {
            Vec::new()
        }
    }

    pub async fn add_dice_roll(&self, hash: &str, roll: DiceRoll) {
        let mut state = self.state.lock().await;
        let room = state.entry(hash.to_string()).or_insert_with(RoomState::default);
        room.rolls.push(roll);
    }

    pub async fn dice_rolls(&self, hash: &str) -> Vec<DiceRoll> {
        let state = self.state.lock().await;
        state
            .get(hash)
            .map(|r| r.rolls.clone())
            .unwrap_or_default()
    }
}