use std::sync::Arc;
use serde::Serialize;
use tokio::sync::Mutex;
use uuid::Uuid;
use crate::Error;

#[derive(Clone, Debug, Serialize)]
pub struct Room {
    pub hash: String
}

#[derive(Clone)]
pub struct ModelController {
    room_store: Arc<Mutex<Vec<Option<Room>>>>,
}

impl ModelController {
    pub async fn new() -> Result<Self, crate::Error> {
        Ok(Self {
            room_store: Arc::default()
        })
    }
}

impl ModelController {
    pub async fn create_room(&self) -> Result<Room, Error> {
        let mut store = self.room_store.lock().await;
        let hash = Uuid::new_v4().to_string();
        let room = Room {
            hash
        };
        store.push(Some(room.clone()));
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
        Ok(room)
    }
}