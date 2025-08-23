use std::collections::HashMap;
use std::sync::Arc;
use serde::Serialize;
use tokio::sync::{broadcast, Mutex};
use uuid::Uuid;
use crate::Error;

#[derive(Clone, Debug, Serialize)]
pub struct Room {
    pub hash: String
}

#[derive(Clone)]
pub struct ModelController {
    room_store: Arc<Mutex<Vec<Option<Room>>>>,
    broadcasters: Arc<Mutex<HashMap<String, broadcast::Sender<String>>>>,
}

impl ModelController {
    pub async fn new() -> Result<Self, crate::Error> {
        Ok(Self {
            room_store: Arc::default(),
            broadcasters: Arc::default(),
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
        map.entry(hash).or_insert_with(|| broadcast::channel::<String>(100).0);
        Ok(room)
    }

    pub async fn list_rooms(&self) -> Result<Vec<Room>, Error> {
        let store = self.room_store.lock().await;
        let rooms = store.iter().filter_map(|t| t.clone()).collect();
        Ok(rooms)
    }

    pub async fn delete_room(&self, hash: String) -> Result<Room, Error> {
        let mut store = self.room_store.lock().await;
        let room = store.iter()
            .position(|r| matches!(r, Some(room) if room.hash == hash))
            .map(|i| store.get_mut(i).and_then(|r| r.take()))
            .flatten()
            .ok_or(Error::RoomInvalid)?;
        // remove broadcaster
        let mut map = self.broadcasters.lock().await;
        map.remove(&room.hash);
        Ok(room)
    }

    pub async fn broadcaster_for(&self, hash: &str) -> broadcast::Sender<String> {
        let mut map = self.broadcasters.lock().await;
        map.entry(hash.to_string()).or_insert_with(|| broadcast::channel::<String>(100).0).clone()
    }
}