use crate::Error;
use serde::{Serialize, Deserialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex};
use tokio::time::{sleep, timeout, Duration, Instant};
use uuid::Uuid;
use redis::AsyncCommands;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Room {
    pub hash: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DiceRoll {
    pub player_id: Option<String>,
    pub dice: Vec<String>,
    pub results: Vec<serde_json::Value>,
    #[serde(default)]
    pub exploding: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlayerInfo {
    pub id: String,
    pub name: String,
    pub color: String,
    pub online: bool,
}

#[derive(Default, Clone, Serialize, Deserialize)]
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
    redis_client: Option<redis::Client>,
}

impl ModelController {
    pub async fn new() -> Result<Self, crate::Error> {
        let redis_url = std::env::var("ROOMS_REDIS_URL").or_else(|_| std::env::var("REDIS_URL"));
        let mut redis_client: Option<redis::Client> = None;

        match redis_url {
            Ok(url) => {
                println!("[startup][redis] Redis URL detected: {}", url);
                match redis::Client::open(url) {
                    Ok(c) => {
                        println!("[startup][redis] Redis client created. Probing availability (up to 30s)...");
                        let start = Instant::now();

                        loop {
                            let remaining = Duration::from_secs(30).saturating_sub(start.elapsed());
                            if remaining.is_zero() {
                                eprintln!("[startup][redis] Redis not reachable within 30s. Continuing without Redis.");
                                break;
                            }

                            let attempt_timeout = remaining.min(Duration::from_secs(2));
                            match timeout(attempt_timeout, c.get_tokio_connection()).await {
                                Ok(Ok(mut conn)) => {
                                    let ping_res: redis::RedisResult<String> = redis::cmd("PING").query_async(&mut conn).await;
                                    match ping_res {
                                        Ok(p) => {
                                            println!("[startup][redis] Connected to Redis (PING={}).", p);
                                            redis_client = Some(c.clone());
                                            break;
                                        }
                                        Err(e) => {
                                            eprintln!("[startup][redis] Connected but PING failed: {}. Retrying...", e);
                                        }
                                    }
                                }
                                Ok(Err(e)) => {
                                    eprintln!("[startup][redis] Connection attempt failed: {}. Retrying...", e);
                                }
                                Err(_) => {
                                    eprintln!("[startup][redis] Connection attempt timed out. Retrying...");
                                }
                            }
                            sleep(Duration::from_millis(500)).await;
                        }
                    }
                    Err(e) => {
                        eprintln!("[startup][redis] Failed to create Redis client: {}", e);
                    }
                }
            }
            Err(_) => {
                println!("[startup][redis] No Redis URL configured. Running without Redis persistence.");
            }
        };

        let mc = Self {
            room_store: Arc::default(),
            broadcasters: Arc::default(),
            state: Arc::default(),
            redis_client,
        };

        if mc.redis_client.is_some() {
            println!("[startup][redis] Attempting to restore state from Redis...");
            mc.restore_from_redis().await;
            println!("[startup][redis] Restore phase completed.");
        } else {
            println!("[startup][redis] Redis disabled; skipping restore.");
        }
        Ok(mc)
    }
}

impl ModelController {
    async fn with_redis_conn<T, F, Fut>(&self, f: F) -> Option<T>
    where
        F: FnOnce(redis::aio::Connection) -> Fut,
        Fut: std::future::Future<Output = T>,
    {
        let client = match &self.redis_client {
            Some(c) => c.clone(),
            None => {
                println!("[redis] Skipping operation: Redis not configured.");
                return None;
            }
        };
        println!("[redis] Obtaining Redis connection (tokio)...");
        match client.get_tokio_connection().await {
            Ok(conn) => {
                println!("[redis] Connection acquired.");
                Some(f(conn).await)
            }
            Err(e) => {
                eprintln!("[redis] Failed to get Redis connection: {}", e);
                None
            }
        }
    }

    async fn persist_rooms_add(&self, hash: &str) {
        let key = "rooms:hashes";
        let hash = hash.to_string();
        println!("[redis] Adding room hash to set {}: {}", key, hash);
        let _ = self
            .with_redis_conn(|mut conn| async move {
                let res: redis::RedisResult<i32> = conn.sadd(key, hash).await;
                if let Err(e) = res {
                    eprintln!("[redis] Error SADD rooms: {}", e);
                } else {
                    println!("[redis] SADD ok.");
                }
            })
            .await;
    }

    async fn persist_rooms_remove(&self, hash: &str) {
        let key = "rooms:hashes";
        let hash = hash.to_string();
        println!("[redis] Removing room hash from set {}: {}", key, hash);
        let _ = self
            .with_redis_conn(|mut conn| async move {
                let res: redis::RedisResult<i32> = conn.srem(key, hash).await;
                if let Err(e) = res {
                    eprintln!("[redis] Error SREM rooms: {}", e);
                } else {
                    println!("[redis] SREM ok.");
                }
            })
            .await;
    }

    async fn persist_room_state(&self, hash: &str) {
        let snapshot: Option<RoomState> = {
            let guard = self.state.lock().await;
            guard.get(hash).cloned()
        };
        if let Some(state) = snapshot {
            let key = format!("roomstate:{}", hash);
            let json = match serde_json::to_string(&state) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("[redis] Failed to serialize room state for {}: {}", hash, e);
                    return;
                }
            };
            println!("[redis] Persisting room state to key {}", key);
            let _ = self
                .with_redis_conn(|mut conn| async move {
                    let res: redis::RedisResult<()> = conn.set(key, json).await;
                    if let Err(e) = res {
                        eprintln!("[redis] Error SET roomstate: {}", e);
                    } else {
                        println!("[redis] SET ok.");
                    }
                })
                .await;
        } else {
            println!("[redis] No state snapshot found for {}, skipping persist.", hash);
        }
    }

    async fn restore_from_redis(&self) {
        let Some(client) = &self.redis_client else { 
            println!("[startup][redis] Redis not configured, skipping restore.");
            return; 
        };
        println!("[startup][redis] Loading room hashes from Redis set rooms:hashes ...");
        let hashes: Vec<String> = match client.get_tokio_connection().await {
            Ok(mut conn) => {
                match conn.smembers::<_, Vec<String>>("rooms:hashes").await {
                    Ok(v) => {
                        println!("[startup][redis] Found {} room(s) in Redis.", v.len());
                        v
                    }
                    Err(e) => {
                        eprintln!("[startup][redis] Failed to read rooms:hashes: {}", e);
                        Vec::new()
                    }
                }
            }
            Err(e) => {
                eprintln!("[startup][redis] Could not obtain connection to fetch rooms: {}", e);
                Vec::new()
            }
        };

        {
            let mut store = self.room_store.lock().await;
            for h in &hashes {
                store.push(Some(Room { hash: h.clone() }));
            }
        }

        {
            let mut map = self.broadcasters.lock().await;
            for h in &hashes {
                map.entry(h.clone()).or_insert_with(|| broadcast::channel::<String>(100).0);
            }
        }

        for h in &hashes {
            let key = format!("roomstate:{}", h);
            println!("[startup][redis] Restoring state for room {} from key {}", h, key);
            let data: Option<String> = match client.get_tokio_connection().await {
                Ok(mut conn) => match conn.get::<_, String>(key).await {
                    Ok(s) => Some(s),
                    Err(e) => {
                        eprintln!("[startup][redis] Failed to GET {}: {}", h, e);
                        None
                    },
                },
                Err(e) => {
                    eprintln!("[startup][redis] Could not obtain connection to fetch room {}: {}", h, e);
                    None
                },
            };
            if let Some(s) = data {
                if let Ok(mut st) = serde_json::from_str::<RoomState>(&s) {
                    st.connections.clear();
                    st.conn_to_player.clear();
                    st.online_players.clear();
                    for p in st.players.values_mut() {
                        p.online = false;
                    }
                    let mut guard = self.state.lock().await;
                    guard.insert(h.clone(), st);
                    println!("[startup][redis] Restored state for room {}.", h);
                } else {
                    eprintln!("[startup][redis] Failed to parse stored state for room {}.", h);
                }
            } else {
                let mut guard = self.state.lock().await;
                guard.entry(h.clone()).or_insert_with(RoomState::default);
                println!("[startup][redis] No stored state for {}, initialized default.", h);
            }
        }
    }

    pub async fn create_room(&self) -> Result<Room, Error> {
        let mut store = self.room_store.lock().await;
        let hash = Uuid::new_v4().to_string();
        let room = Room { hash: hash.clone() };
        store.push(Some(room.clone()));
        drop(store);

        let mut map = self.broadcasters.lock().await;
        map.entry(hash.clone()).or_insert_with(|| broadcast::channel::<String>(100).0);
        drop(map);

        let mut state = self.state.lock().await;
        state.entry(hash.clone()).or_insert_with(RoomState::default);
        drop(state);

        self.persist_rooms_add(&hash).await;
        self.persist_room_state(&hash).await;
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

        let mut map = self.broadcasters.lock().await;
        map.remove(&room.hash);
        drop(map);

        let mut state = self.state.lock().await;
        state.remove(&room.hash);
        drop(state);

        let rhash = room.hash.clone();
        self.persist_rooms_remove(&rhash).await;
        let del_key = format!("roomstate:{}", &rhash);
        println!("[redis] Deleting key {} due to room deletion", del_key);
        self.with_redis_conn(|mut conn| async move {
            let res: redis::RedisResult<i32> = redis::Cmd::del(&[del_key]).query_async(&mut conn).await;
            if let Err(e) = res {
                eprintln!("[redis] Error DEL roomstate: {}", e);
            } else {
                println!("[redis] DEL ok.");
            }
            0
        }).await;
        Ok(room)
    }

    pub async fn broadcaster_for(&self, hash: &str) -> broadcast::Sender<String> {
        let mut map = self.broadcasters.lock().await;
        map.entry(hash.to_string())
            .or_insert_with(|| broadcast::channel::<String>(100).0)
            .clone()
    }

    pub async fn add_connection(&self, hash: &str, conn_id: String, player_id: String) {
        let mut state = self.state.lock().await;
        let room = state.entry(hash.to_string()).or_insert_with(RoomState::default);
        room.connections.insert(conn_id.clone());
        room.conn_to_player.insert(conn_id.clone(), player_id.clone());
        room.online_players.insert(player_id.clone());
        if let Some(info) = room.players.get_mut(&player_id) {
            info.online = true;
        }
        let hash_s = hash.to_string();
        drop(state);
        self.persist_room_state(&hash_s).await;
    }

    pub async fn remove_connection(&self, hash: &str, conn_id: &str) {
        let mut state = self.state.lock().await;
        if let Some(room) = state.get_mut(hash) {
            room.connections.remove(conn_id);
            if let Some(pid) = room.conn_to_player.remove(conn_id) {
                let still_online = room.conn_to_player.values().any(|p| p == &pid);
                if !still_online {
                    room.online_players.remove(&pid);
                    if let Some(info) = room.players.get_mut(&pid) {
                        info.online = false;
                    }
                }
            }
        }
        let hash_s = hash.to_string();
        drop(state);
        self.persist_room_state(&hash_s).await;
    }

    pub async fn set_room_name(&self, hash: &str, name: String) {
        let mut state = self.state.lock().await;
        let room = state.entry(hash.to_string()).or_insert_with(RoomState::default);
        room.room_name = Some(name);
        let hash_s = hash.to_string();
        drop(state);
        self.persist_room_state(&hash_s).await;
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
        let hash_s = hash.to_string();
        drop(state);
        self.persist_room_state(&hash_s).await;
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
        let hash_s = hash.to_string();
        drop(state);
        self.persist_room_state(&hash_s).await;
    }

    pub async fn dice_rolls(&self, hash: &str) -> Vec<DiceRoll> {
        let state = self.state.lock().await;
        state
            .get(hash)
            .map(|r| r.rolls.clone())
            .unwrap_or_default()
    }
}