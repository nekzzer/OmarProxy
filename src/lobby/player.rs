use std::collections::HashMap;
use uuid::Uuid;

pub struct PlayerManager {
    players: HashMap<Uuid, String>,
}
impl PlayerManager {
    pub fn new() -> Self {
        Self {
            players: HashMap::new(),
        }
    }
    pub fn add_player(&mut self, id: Uuid, name: String) {
        self.players.insert(id, name);
    }
    pub fn remove_player(&mut self, id: &Uuid) {
        self.players.remove(id);
    }
    pub fn roster(&self) -> HashMap<Uuid, String> {
        self.players
            .values()
            .map(|name| {
                let mut hash = md5::compute(format!("OfflinePlayer:{name}")).0;
                hash[6] = (hash[6] & 15) | 0x30;
                hash[8] = (hash[8] & 63) | 0x80;
                (Uuid::from_bytes(hash), name.clone())
            })
            .collect()
    }
    pub fn count(&self) -> usize {
        self.players.len()
    }
}
